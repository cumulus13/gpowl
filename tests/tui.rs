#![allow(clippy::unwrap_used)]

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use gpowl::config::ThemeName;
use gpowl::history::History;
use gpowl::model::Snapshot;
use gpowl::sampler::Collector;
use gpowl::tui::app::{Action, App, Mode};
use gpowl::tui::ui::draw;
use ratatui::{backend::TestBackend, Terminal};
use std::sync::Arc;

fn app() -> App {
    let snapshot = Collector::new(gpowl::backend::demo()).collect(1000);
    App::new(Arc::new(snapshot), ThemeName::Dark)
}

fn press(app: &mut App, code: KeyCode) -> Action {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn render(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| draw(f, app, &History::new(10))).unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect()
}

#[test]
fn renders_gpus_and_processes() {
    let screen = render(&app(), 120, 40);
    assert!(screen.contains("Demo GeForce"));
    assert!(screen.contains("Demo Radeon"));
    assert!(screen.contains("python"));
}

#[test]
fn survives_tiny_terminals_popups_and_no_gpus() {
    let mut a = app();
    for (w, h) in [(1, 1), (10, 3), (40, 10), (80, 12)] {
        render(&a, w, h);
    }
    press(&mut a, KeyCode::Char('?'));
    for (w, h) in [(1, 1), (20, 5), (80, 24)] {
        render(&a, w, h);
    }
    let empty = App::new(Arc::new(Snapshot::default()), ThemeName::Light);
    assert!(render(&empty, 80, 20).contains("No GPU detected"));
}

#[test]
fn kill_requires_confirmation() {
    let mut a = app();
    press(&mut a, KeyCode::Char('k'));
    assert!(matches!(a.mode, Mode::ConfirmKill { .. }));
    assert_eq!(press(&mut a, KeyCode::Enter), Action::None);
    press(&mut a, KeyCode::Char('k'));
    assert!(matches!(
        press(&mut a, KeyCode::Char('y')),
        Action::Kill { .. }
    ));
}

#[test]
fn filter_narrows_rows_and_clears() {
    let mut a = app();
    press(&mut a, KeyCode::Char('/'));
    for c in "pyth".chars() {
        press(&mut a, KeyCode::Char(c));
    }
    assert_eq!(a.rows().len(), 2);
    press(&mut a, KeyCode::Esc);
    assert_eq!(a.rows().len(), 4);
    assert_eq!(press(&mut a, KeyCode::Char('q')), Action::Quit);
}
