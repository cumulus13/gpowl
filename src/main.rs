use anyhow::{bail, Context};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_version_flag::colorful_version;
use clap_color_help::default_styles;
use gpowl::config::{Config, ThemeName};
use gpowl::sampler::{Collector, Sampler};
use gpowl::{backend, export, tui};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "gpowl",
    version,
    about = "htop for GPUs: terminal UI and web dashboard",
    styles = default_styles()
)]
struct Cli {
    /// Configuration file (default: platform config directory).
    #[arg(short, long, global = true, env = "GPOWL_CONFIG")]
    config: Option<PathBuf>,
    /// Refresh interval in milliseconds (200-60000).
    #[arg(short, long, global = true)]
    interval: Option<u64>,
    /// Use simulated GPUs.
    #[arg(long, global = true)]
    demo: bool,
    /// Terminal theme.
    #[arg(long, global = true, value_enum)]
    theme: Option<ThemeName>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Interactive terminal UI (default).
    Top,
    /// Web dashboard, JSON API and Prometheus metrics.
    #[cfg(feature = "web")]
    Serve(ServeArgs),
    /// Print one sample and exit.
    Snapshot {
        #[arg(short, long, value_enum, default_value = "table")]
        format: Format,
        /// Include processes in table output.
        #[arg(short, long)]
        processes: bool,
    },
    /// Print samples continuously, for logging.
    Stream {
        #[arg(short, long, value_enum, default_value = "json")]
        format: StreamFormat,
        /// Stop after this many samples.
        #[arg(short = 'n', long)]
        count: Option<u64>,
    },
    /// Diagnose which GPUs and backends are visible.
    Doctor,
    /// Manage the configuration file.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Generate shell completions.
    Completions { shell: clap_complete::Shell },
}

#[cfg(feature = "web")]
#[derive(clap::Args)]
struct ServeArgs {
    /// Address to listen on.
    #[arg(short, long)]
    bind: Option<std::net::IpAddr>,
    /// TCP port (0 picks a free one).
    #[arg(short, long)]
    port: Option<u16>,
    /// Require this bearer token.
    #[arg(long, env = "GPOWL_TOKEN", hide_env_values = true)]
    token: Option<String>,
    /// Allow a non-loopback address without a token.
    #[arg(long)]
    allow_insecure: bool,
    /// Open the dashboard in the default browser.
    #[arg(long)]
    open: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Table,
    Json,
    Csv,
    Prometheus,
}

#[derive(Clone, Copy, ValueEnum)]
enum StreamFormat {
    Json,
    Csv,
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Print the default configuration file location.
    Path,
    /// Print the effective configuration (token redacted).
    Show,
    /// Write a default configuration file.
    Init {
        #[arg(long)]
        force: bool,
    },
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 2 && (args[1] == "-V" || args[1] == "--version") {
        let version = colorful_version!();
        version.print_and_exit()
    }
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            // A closed pipe (`gpowl stream | head`) is a normal way to stop.
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe)
            {
                return ExitCode::SUCCESS;
            }
            eprintln!("gpowl: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    // These commands must work even when the configuration file is broken.
    match &cli.command {
        Some(Command::Completions { shell }) => {
            clap_complete::generate(*shell, &mut Cli::command(), "gpowl", &mut std::io::stdout());
            return Ok(ExitCode::SUCCESS);
        }
        Some(Command::Config {
            action: ConfigAction::Path,
        }) => {
            let path = Config::default_path().context("no home directory")?;
            writeln!(std::io::stdout(), "{}", path.display())?;
            return Ok(ExitCode::SUCCESS);
        }
        Some(Command::Config {
            action: ConfigAction::Init { force },
        }) => return init_config(cli.config.clone(), *force),
        _ => {}
    }

    let mut config = Config::load(cli.config.as_deref())?;
    if let Some(ms) = cli.interval {
        config.interval_ms = ms;
    }
    if let Some(theme) = cli.theme {
        config.theme = theme;
    }
    config.validate()?;
    let detect = || {
        if cli.demo {
            backend::demo()
        } else {
            backend::detect()
        }
    };
    let collector = || Collector::new(detect()).with_config(&config);

    match cli.command.unwrap_or(Command::Top) {
        Command::Top => {
            if !std::io::stdout().is_terminal() {
                bail!("the terminal UI needs a terminal; use `gpowl snapshot` or `gpowl stream`");
            }
            let sampler = Sampler::start(collector(), &config)?;
            tui::run(&sampler, config.theme, !cli.demo)?;
        }
        #[cfg(feature = "web")]
        Command::Serve(args) => serve(collector(), config, args)?,
        Command::Snapshot { format, processes } => {
            let mut c = collector();
            // Utilization counters are rates: they need two readings.
            c.collect(config.interval_ms);
            std::thread::sleep(Duration::from_millis(config.interval_ms.min(1000)));
            let s = c.collect(config.interval_ms);
            let text = match format {
                Format::Table => export::table(&s, processes),
                Format::Json => serde_json::to_string_pretty(&s)? + "\n",
                Format::Csv => format!("{}\n{}", export::CSV_HEADER, export::csv_rows(&s)),
                Format::Prometheus => export::prometheus(&s),
            };
            std::io::stdout().write_all(text.as_bytes())?;
        }
        Command::Stream { format, count } => {
            let mut c = collector();
            let mut out = std::io::stdout().lock();
            if matches!(format, StreamFormat::Csv) {
                writeln!(out, "{}", export::CSV_HEADER)?;
            }
            c.collect(config.interval_ms);
            let mut sent = 0;
            while count.is_none_or(|n| sent < n) {
                std::thread::sleep(Duration::from_millis(config.interval_ms));
                let s = c.collect(config.interval_ms);
                match format {
                    StreamFormat::Json => writeln!(out, "{}", serde_json::to_string(&s)?)?,
                    StreamFormat::Csv => out.write_all(export::csv_rows(&s).as_bytes())?,
                }
                out.flush()?;
                sent += 1;
            }
        }
        Command::Doctor => {
            let detection = detect();
            let mut out = std::io::stdout().lock();
            writeln!(
                out,
                "gpowl {} on {} {}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            )?;
            for b in &detection.backends {
                writeln!(out, "backend ready: {}", b.name())?;
            }
            for w in &detection.warnings {
                writeln!(out, "backend unavailable: {}", export::clean(w))?;
            }
            let mut c = Collector::new(detection);
            c.collect(config.interval_ms);
            std::thread::sleep(Duration::from_millis(500));
            let s = c.collect(config.interval_ms);
            writeln!(
                out,
                "GPUs found: {}\n{}",
                s.gpus.len(),
                export::table(&s, false)
            )?;
            if s.gpus.is_empty() {
                return Ok(ExitCode::from(2));
            }
        }
        Command::Config {
            action: ConfigAction::Show,
        } => {
            if config.web.token.is_some() {
                config.web.token = Some("<redacted>".into());
            }
            write!(std::io::stdout(), "{}", toml::to_string_pretty(&config)?)?;
        }
        Command::Config { .. } | Command::Completions { .. } => {
            unreachable!("handled before loading the configuration")
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn init_config(explicit: Option<PathBuf>, force: bool) -> anyhow::Result<ExitCode> {
    let path = explicit
        .or_else(Config::default_path)
        .context("no home directory")?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).truncate(true);
    if force {
        options.create(true);
    } else {
        options.create_new(true);
    }
    // The file may later hold a token.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&path)
        .with_context(|| {
            format!(
                "cannot create {} (use --force to overwrite)",
                path.display()
            )
        })?
        .write_all(toml::to_string_pretty(&Config::default())?.as_bytes())?;
    writeln!(std::io::stdout(), "wrote {}", path.display())?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(feature = "web")]
fn serve(collector: Collector, config: Config, args: ServeArgs) -> anyhow::Result<()> {
    use gpowl::web;
    let ip = match args.bind {
        Some(ip) => ip,
        None => config
            .web
            .bind
            .parse()
            .context("invalid web.bind address")?,
    };
    let address = std::net::SocketAddr::new(ip, args.port.unwrap_or(config.web.port));
    let token = args.token.or_else(|| config.web.token.clone());
    web::check_exposure(address, token.as_deref(), args.allow_insecure)?;

    let sampler = Sampler::start(collector, &config)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .with_context(|| format!("cannot listen on {address}"))?;
        let local = listener.local_addr()?;
        let (stop, stopped) = tokio::sync::watch::channel(false);
        let state = web::AppState::new(
            sampler.subscribe(),
            sampler.history(),
            token.clone(),
            ip.is_loopback(),
            stopped,
        );
        let url = if local.ip().is_unspecified() {
            format!("http://localhost:{}", local.port())
        } else {
            format!("http://{local}")
        };
        eprintln!("gpowl dashboard: {url}  (Ctrl+C to stop)");
        if !ip.is_loopback() {
            eprintln!("warning: traffic is plain HTTP; use a TLS reverse proxy or SSH tunnel");
        }
        if args.open {
            open_browser(&url);
        }
        tokio::spawn(async move {
            shutdown_signal().await;
            let _ = stop.send(true);
        });
        web::serve(listener, state).await?;
        Ok(())
    })
}

#[cfg(feature = "web")]
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(feature = "web")]
fn open_browser(url: &str) {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    if let Err(e) = std::process::Command::new(program)
        .args(args)
        .arg(url)
        .spawn()
    {
        eprintln!("could not open a browser: {e}");
    }
}
