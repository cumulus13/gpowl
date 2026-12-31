//! Interactive terminal interface.

pub mod app;
pub mod theme;
pub mod ui;

use crate::config::ThemeName;
use crate::sampler::Sampler;
use app::{Action, App};
use crossterm::event::{self, Event, KeyEventKind};
use std::time::Duration;
use sysinfo::{Pid, ProcessesToUpdate, Signal, System};

/// Runs until the user quits. `allow_kill` is false for simulated data, whose
/// process ids may belong to unrelated real processes.
pub fn run(sampler: &Sampler, theme: ThemeName, allow_kill: bool) -> std::io::Result<()> {
    let mut receiver = sampler.subscribe();
    let history = sampler.history();
    let mut app = App::new(receiver.borrow_and_update().clone(), theme);
    // `init` also installs a panic hook that restores the terminal.
    let mut terminal = ratatui::try_init()?;
    let result = (|| loop {
        if receiver.has_changed().unwrap_or(false) {
            app.update(receiver.borrow_and_update().clone());
        }
        {
            let history = history
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            terminal.draw(|f| ui::draw(f, &app, &history))?;
        }
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        // Windows also reports key releases; act on presses only.
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        app.status.clear();
        match app.on_key(key) {
            Action::Quit => return Ok(()),
            Action::ChangeInterval(ms) => sampler.set_interval_ms(ms),
            Action::Kill { pid, name } => {
                app.status = if allow_kill {
                    match terminate(pid, &name) {
                        Ok(()) => format!("Sent termination to {name} (pid {pid})"),
                        Err(e) => format!("Cannot terminate pid {pid}: {e}"),
                    }
                } else {
                    "Terminating processes is disabled in demo mode".into()
                };
            }
            Action::None => {}
        }
    })();
    ratatui::try_restore()?;
    result
}

/// Terminates a process after re-checking that the pid still has the name the
/// user confirmed (guards against pid reuse).
fn terminate(pid: u32, expected_name: &str) -> Result<(), &'static str> {
    if pid <= 4 || pid == std::process::id() {
        return Err("protected process");
    }
    let target = Pid::from_u32(pid);
    let mut system = System::new().map_err(|_| "process information is unsupported")?;
    system.refresh_processes(ProcessesToUpdate::Some(&[target]), true);
    let process = system.process(target).ok_or("process no longer exists")?;
    if process.name().to_string_lossy() != expected_name {
        return Err("pid now belongs to another process");
    }
    // `kill_with` returns None where SIGTERM does not exist (Windows).
    let sent = process
        .kill_with(Signal::Term)
        .unwrap_or_else(|| process.kill());
    if sent {
        Ok(())
    } else {
        Err("permission denied")
    }
}
