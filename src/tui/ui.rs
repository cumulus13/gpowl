use super::app::{App, Mode, Sort};
use super::theme::Theme;
use crate::export::{bytes, clean, metric};
use crate::history::History;
use crate::model::Gpu;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Cell, Clear, Paragraph, Row, Sparkline, Table, TableState};

const PANEL_HEIGHT: u16 = 7;

pub fn draw(frame: &mut Frame, app: &App, history: &History) {
    let theme = Theme::of(app.theme);
    let base = Style::new().fg(theme.fg).bg(theme.bg);
    frame.render_widget(Block::new().style(base), frame.area());

    let count = app.snapshot.gpus.len() as u16;
    let available = frame.area().height.saturating_sub(8);
    let visible = (available / PANEL_HEIGHT).min(count).max(count.min(1));
    let [header, gpus, table, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(visible * PANEL_HEIGHT),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    draw_header(frame, header, app, &theme);
    if app.snapshot.gpus.is_empty() {
        frame.render_widget(
            Paragraph::new("No GPU detected. Run `gpowl doctor`, or try `gpowl --demo`.")
                .style(Style::new().fg(theme.warn)),
            table,
        );
    } else {
        let start = app.first_gpu.min((count - visible) as usize);
        let areas =
            Layout::vertical(vec![Constraint::Length(PANEL_HEIGHT); visible as usize]).split(gpus);
        for (area, (index, gpu)) in areas
            .iter()
            .zip(app.snapshot.gpus.iter().enumerate().skip(start))
        {
            draw_gpu(frame, *area, index, gpu, history, &theme);
        }
        draw_processes(frame, table, app, &theme);
    }
    draw_footer(frame, footer, app, &theme);

    match &app.mode {
        Mode::Help => popup(
            frame,
            &theme,
            "Keys",
            "↑/↓ PgUp/PgDn  select process\nm u p n        sort: memory, usage, pid, name\n/              filter (Esc clears)\nk or F9        terminate process\nTab            scroll GPUs\nSpace          pause\n+ / -          refresh interval\nt              dark / light theme\nq              quit",
        ),
        Mode::ConfirmKill { pid, name } => popup(
            frame,
            &theme,
            "Terminate process?",
            &format!("{} (pid {pid})\n\nPress y to terminate, any other key to cancel.", clean(name)),
        ),
        Mode::Normal | Mode::Filter => {}
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let s = &app.snapshot;
    let mut spans = vec![
        Span::styled(" gpowl ", Style::new().fg(theme.bg).bg(theme.accent).bold()),
        Span::raw(format!(" {}  {}", clean(&s.host), clean(&s.os))),
        Span::styled(
            format!("  every {} ms", app.interval_ms),
            Style::new().fg(theme.dim),
        ),
    ];
    if app.paused {
        spans.push(Span::styled("  PAUSED", Style::new().fg(theme.warn).bold()));
    }
    if let Some(alert) = s.alerts.first() {
        spans.push(Span::styled(
            format!("  ! {}", clean(&alert.message)),
            Style::new().fg(theme.bad).bold(),
        ));
    } else if let Some(warning) = s.warnings.first() {
        spans.push(Span::styled(
            format!("  {}", clean(warning)),
            Style::new().fg(theme.warn),
        ));
    }
    frame.render_widget(Line::from(spans), area);
}

fn bar<'a>(
    label: &'a str,
    percent: Option<f32>,
    width: usize,
    color: Color,
    theme: &Theme,
) -> Line<'a> {
    let filled = percent.map_or(0, |p| {
        (p.clamp(0.0, 100.0) / 100.0 * width as f32).round() as usize
    });
    Line::from(vec![
        Span::styled(format!("{label:<5}"), Style::new().fg(theme.dim)),
        Span::styled("█".repeat(filled), Style::new().fg(color)),
        Span::styled("░".repeat(width - filled), Style::new().fg(theme.selection)),
        Span::raw(format!(" {:>4}", metric(percent, "%"))),
    ])
}

fn draw_gpu(
    frame: &mut Frame,
    area: Rect,
    index: usize,
    gpu: &Gpu,
    history: &History,
    theme: &Theme,
) {
    let block = Block::bordered()
        .border_style(Style::new().fg(theme.dim))
        .title(
            Line::from(format!(" {index}  {} ", clean(&gpu.name)))
                .style(Style::new().fg(theme.accent).bold()),
        )
        .title(Line::from(format!(" {} via {} ", gpu.vendor.label(), gpu.backend)).right_aligned());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [util, mem, stats, spark] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);

    let width = usize::from(inner.width.saturating_sub(34)).clamp(4, 60);
    let color = theme.level(gpu.utilization.unwrap_or(0.0));
    frame.render_widget(bar("gpu", gpu.utilization, width, color, theme), util);
    let mut memory = bar("mem", gpu.memory_percent(), width, theme.memory, theme);
    if let Some(used) = gpu.memory_used {
        let total = gpu
            .memory_total
            .map(|t| format!(" / {}", bytes(t)))
            .unwrap_or_default();
        memory.push_span(Span::raw(format!("  {}{total}", bytes(used))));
    }
    frame.render_widget(memory, mem);

    let mut parts = vec![
        format!("temp {}", metric(gpu.temperature_c, "°C")),
        format!("power {}", metric(gpu.power_watts, " W")),
    ];
    match (gpu.fan_percent, gpu.fan_rpm) {
        (Some(p), _) => parts.push(format!("fan {p:.0}%")),
        (None, Some(rpm)) => parts.push(format!("fan {rpm} rpm")),
        _ => {}
    }
    if let Some(c) = gpu.clock_mhz {
        parts.push(format!("clock {c} MHz"));
    }
    if let (Some(e), Some(d)) = (gpu.encoder, gpu.decoder) {
        parts.push(format!("enc {e:.0}% dec {d:.0}%"));
    }
    if !gpu.throttle_reasons.is_empty() {
        parts.push(format!("throttled: {}", gpu.throttle_reasons.join(", ")));
    }
    frame.render_widget(Paragraph::new(parts.join("   ")), stats);

    if let Some(series) = history.get(&gpu.id) {
        let skip = series.len().saturating_sub(usize::from(spark.width));
        let data: Vec<Option<u64>> = series
            .iter()
            .skip(skip)
            .map(|p| p.utilization.map(|v| v.round() as u64))
            .collect();
        frame.render_widget(
            Sparkline::default()
                .data(data)
                .max(100)
                .style(Style::new().fg(theme.accent)),
            spark,
        );
    }
}

fn draw_processes(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let head = |name: &str, sort: Sort| {
        Cell::from(if app.sort == sort {
            format!("{name} ▼")
        } else {
            name.to_string()
        })
    };
    let header = Row::new([
        Cell::from("GPU"),
        head("PID", Sort::Pid),
        head("PROCESS", Sort::Name),
        Cell::from("USER"),
        Cell::from("TYPE"),
        head("MEMORY", Sort::Memory),
        head("USAGE", Sort::Utilization),
    ])
    .style(Style::new().fg(theme.dim).bold());
    let rows = app.rows().into_iter().map(|r| {
        let p = r.process;
        Row::new([
            r.gpu.to_string(),
            p.pid.to_string(),
            clean(&p.name),
            p.user.as_deref().map(clean).unwrap_or_else(|| "-".into()),
            format!("{:?}", p.kind).to_lowercase(),
            p.memory_bytes.map_or_else(|| "-".into(), bytes),
            metric(p.gpu_percent, "%"),
        ])
    });
    let table = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Length(8),
            Constraint::Fill(3),
            Constraint::Fill(1),
            Constraint::Length(8),
            Constraint::Length(10),
            Constraint::Length(7),
        ],
    )
    .header(header)
    .row_highlight_style(Style::new().bg(theme.selection).bold());
    let mut state = TableState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(table, area, &mut state);
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let text = if app.mode == Mode::Filter {
        format!("filter: {}▏  Enter keep, Esc clear", app.filter)
    } else if !app.status.is_empty() {
        app.status.clone()
    } else if !app.filter.is_empty() {
        format!("filter: {}  (Esc clears)", app.filter)
    } else {
        "? help  / filter  k kill  t theme  space pause  q quit".into()
    };
    frame.render_widget(Line::styled(text, Style::new().fg(theme.dim)), area);
}

fn popup(frame: &mut Frame, theme: &Theme, title: &str, body: &str) {
    let area = frame.area();
    let width = 56.min(area.width);
    let height = (body.lines().count() as u16 + 3).min(area.height);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(body)
            .wrap(ratatui::widgets::Wrap { trim: false })
            .style(Style::new().fg(theme.fg).bg(theme.bg))
            .block(
                Block::bordered()
                    .title(format!(" {title} "))
                    .border_style(Style::new().fg(theme.accent)),
            ),
        rect,
    );
}
