//! UI state and key handling, independent of the terminal so it can be tested.

use crate::config::ThemeName;
use crate::model::{GpuProcess, Snapshot};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Memory,
    Utilization,
    Pid,
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Filter,
    Help,
    ConfirmKill { pid: u32, name: String },
}

/// Side effects the event loop must perform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Quit,
    Kill { pid: u32, name: String },
    ChangeInterval(u64),
}

#[derive(Debug, Clone)]
pub struct Row {
    pub gpu: usize,
    pub process: GpuProcess,
}

pub struct App {
    pub snapshot: Arc<Snapshot>,
    pub theme: ThemeName,
    pub mode: Mode,
    pub sort: Sort,
    pub filter: String,
    pub selected: usize,
    pub first_gpu: usize,
    pub paused: bool,
    pub interval_ms: u64,
    pub status: String,
}

impl App {
    pub fn new(snapshot: Arc<Snapshot>, theme: ThemeName) -> Self {
        let interval_ms = snapshot.interval_ms;
        Self {
            snapshot,
            theme,
            mode: Mode::Normal,
            sort: Sort::Memory,
            filter: String::new(),
            selected: 0,
            first_gpu: 0,
            paused: false,
            interval_ms,
            status: String::new(),
        }
    }

    pub fn update(&mut self, snapshot: Arc<Snapshot>) {
        if self.paused {
            return;
        }
        // Keep the cursor on the same process while rows reorder.
        let current = self
            .rows()
            .get(self.selected)
            .map(|r| (r.gpu, r.process.pid));
        self.snapshot = snapshot;
        let rows = self.rows();
        self.selected = current
            .and_then(|c| rows.iter().position(|r| (r.gpu, r.process.pid) == c))
            .unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
        self.first_gpu = self
            .first_gpu
            .min(self.snapshot.gpus.len().saturating_sub(1));
    }

    pub fn rows(&self) -> Vec<Row> {
        let needle = self.filter.to_lowercase();
        let mut rows: Vec<Row> = self
            .snapshot
            .gpus
            .iter()
            .enumerate()
            .flat_map(|(gpu, g)| {
                g.processes.iter().map(move |p| Row {
                    gpu,
                    process: p.clone(),
                })
            })
            .filter(|r| {
                needle.is_empty()
                    || r.process.name.to_lowercase().contains(&needle)
                    || r.process.pid.to_string().contains(&needle)
            })
            .collect();
        rows.sort_by(|a, b| {
            let (a, b) = (&a.process, &b.process);
            match self.sort {
                Sort::Memory => b.memory_bytes.cmp(&a.memory_bytes),
                Sort::Utilization => b
                    .gpu_percent
                    .unwrap_or(-1.0)
                    .total_cmp(&a.gpu_percent.unwrap_or(-1.0)),
                Sort::Pid => a.pid.cmp(&b.pid),
                Sort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            }
            .then(a.pid.cmp(&b.pid))
        });
        rows
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        match self.mode.clone() {
            Mode::Help => self.mode = Mode::Normal,
            Mode::ConfirmKill { pid, name } => {
                self.mode = Mode::Normal;
                if matches!(key.code, KeyCode::Char('y' | 'Y')) {
                    return Action::Kill { pid, name };
                }
                self.status = "Cancelled".into();
            }
            Mode::Filter => match key.code {
                KeyCode::Enter => self.mode = Mode::Normal,
                KeyCode::Esc => {
                    self.filter.clear();
                    self.mode = Mode::Normal;
                }
                KeyCode::Backspace => {
                    self.filter.pop();
                    self.selected = 0;
                }
                KeyCode::Char(c) => {
                    self.filter.push(c);
                    self.selected = 0;
                }
                _ => {}
            },
            Mode::Normal => return self.normal_key(key.code),
        }
        Action::None
    }

    fn normal_key(&mut self, code: KeyCode) -> Action {
        let last = self.rows().len().saturating_sub(1);
        match code {
            KeyCode::Char('q') | KeyCode::F(10) => return Action::Quit,
            KeyCode::Esc => self.filter.clear(),
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(10),
            KeyCode::PageDown => self.selected = (self.selected + 10).min(last),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::Tab => {
                self.first_gpu = (self.first_gpu + 1) % self.snapshot.gpus.len().max(1);
            }
            KeyCode::Char('m') => self.sort = Sort::Memory,
            KeyCode::Char('u') => self.sort = Sort::Utilization,
            KeyCode::Char('p') => self.sort = Sort::Pid,
            KeyCode::Char('n') => self.sort = Sort::Name,
            KeyCode::Char(' ') => self.paused = !self.paused,
            KeyCode::Char('t') => {
                self.theme = match self.theme {
                    ThemeName::Dark => ThemeName::Light,
                    ThemeName::Light => ThemeName::Dark,
                };
            }
            KeyCode::Char('/') => self.mode = Mode::Filter,
            KeyCode::Char('?' | 'h') | KeyCode::F(1) => self.mode = Mode::Help,
            KeyCode::Char('k') | KeyCode::F(9) => {
                if let Some(row) = self.rows().get(self.selected) {
                    self.mode = Mode::ConfirmKill {
                        pid: row.process.pid,
                        name: row.process.name.clone(),
                    };
                }
            }
            KeyCode::Char('+') => {
                self.interval_ms = (self.interval_ms + 250).min(crate::config::MAX_INTERVAL_MS);
                return Action::ChangeInterval(self.interval_ms);
            }
            KeyCode::Char('-') => {
                self.interval_ms = self
                    .interval_ms
                    .saturating_sub(250)
                    .max(crate::config::MIN_INTERVAL_MS);
                return Action::ChangeInterval(self.interval_ms);
            }
            _ => {}
        }
        Action::None
    }
}
