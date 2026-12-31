//! Background sampling. One thread owns the backends (vendor handles are used
//! from a single thread) and publishes immutable snapshots on a watch channel.

use crate::alerts::AlertEngine;
use crate::backend::{self, Detection};
use crate::config::{Config, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use crate::history::History;
use crate::model::{Gpu, Snapshot};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, Users};
use tokio::sync::watch;

/// Turns backend output into a complete [`Snapshot`].
pub struct Collector {
    detection: Detection,
    alerts: AlertEngine,
    /// `None` where process information is unsupported.
    system: Option<System>,
    users: Option<Users>,
    host: String,
    os: String,
}

impl Collector {
    pub fn new(detection: Detection) -> Self {
        Self {
            detection,
            alerts: AlertEngine::new(Default::default()),
            system: System::new().ok(),
            users: Users::new_with_refreshed_list().ok(),
            host: System::host_name().unwrap_or_else(|_| "localhost".into()),
            os: System::long_os_version().unwrap_or_else(|_| std::env::consts::OS.into()),
        }
    }

    pub fn with_config(mut self, config: &Config) -> Self {
        self.alerts = AlertEngine::new(config.alerts.clone());
        self
    }

    pub fn collect(&mut self, interval_ms: u64) -> Snapshot {
        let mut gpus: Vec<Gpu> = Vec::new();
        let mut warnings = Vec::new();
        for backend in &mut self.detection.backends {
            let name = backend.name();
            // A buggy driver binding must degrade one backend, not the program.
            match catch_unwind(AssertUnwindSafe(|| backend.sample())) {
                Ok(Ok(found)) => backend::merge(&mut gpus, found),
                Ok(Err(e)) => warnings.push(format!("{name}: {e}")),
                Err(_) => warnings.push(format!("{name}: backend crashed during sampling")),
            }
        }
        if gpus.is_empty() {
            warnings.extend(self.detection.warnings.iter().cloned());
        }
        self.resolve_processes(&mut gpus);
        Snapshot {
            timestamp_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            host: self.host.clone(),
            os: self.os.clone(),
            interval_ms,
            alerts: self.alerts.evaluate(&gpus),
            gpus,
            warnings,
        }
    }

    fn resolve_processes(&mut self, gpus: &mut [Gpu]) {
        let pids: Vec<Pid> = gpus
            .iter()
            .flat_map(|g| &g.processes)
            .map(|p| Pid::from_u32(p.pid))
            .collect();
        if let (false, Some(system)) = (pids.is_empty(), self.system.as_mut()) {
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&pids),
                true,
                ProcessRefreshKind::nothing().with_user(UpdateKind::OnlyIfNotSet),
            );
        }
        for process in gpus.iter_mut().flat_map(|g| &mut g.processes) {
            let found = self
                .system
                .as_ref()
                .and_then(|s| s.process(Pid::from_u32(process.pid)));
            if process.name.is_empty() {
                process.name = found.map_or_else(
                    || format!("pid {}", process.pid),
                    |p| p.name().to_string_lossy().into_owned(),
                );
            }
            if process.user.is_none() {
                process.user = found
                    .and_then(|p| p.user_id())
                    .and_then(|id| self.users.as_ref()?.get_user_by_id(id))
                    .map(|u| u.name().to_string());
            }
        }
    }
}

/// Handle to the sampling thread. Dropping it stops the thread.
pub struct Sampler {
    receiver: watch::Receiver<Arc<Snapshot>>,
    history: Arc<RwLock<History>>,
    interval: Arc<AtomicU64>,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Sampler {
    /// Takes the first sample synchronously so consumers never see "no data".
    pub fn start(mut collector: Collector, config: &Config) -> std::io::Result<Self> {
        let interval = Arc::new(AtomicU64::new(config.interval_ms));
        let history = Arc::new(RwLock::new(History::new(config.history)));
        let first = Arc::new(collector.collect(config.interval_ms));
        history
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(&first);
        let (sender, receiver) = watch::channel(first);
        let (stop, stopped) = mpsc::channel::<()>();
        let (shared_history, shared_interval) = (history.clone(), interval.clone());
        let thread = std::thread::Builder::new()
            .name("gpowl-sampler".into())
            .spawn(move || {
                let mut next = Instant::now();
                loop {
                    let every = shared_interval.load(Ordering::Relaxed);
                    next += Duration::from_millis(every);
                    let wait = next.saturating_duration_since(Instant::now());
                    if !matches!(
                        stopped.recv_timeout(wait),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                    // After sleep/hibernate, do not replay missed ticks.
                    if Instant::now().saturating_duration_since(next) > Duration::from_millis(every)
                    {
                        next = Instant::now();
                    }
                    let snapshot = Arc::new(collector.collect(every));
                    shared_history
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(&snapshot);
                    sender.send_replace(snapshot);
                }
            })?;
        Ok(Self {
            receiver,
            history,
            interval,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.receiver.clone()
    }

    pub fn history(&self) -> Arc<RwLock<History>> {
        self.history.clone()
    }

    pub fn interval_ms(&self) -> u64 {
        self.interval.load(Ordering::Relaxed)
    }

    pub fn set_interval_ms(&self, ms: u64) {
        self.interval.store(
            ms.clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS),
            Ordering::Relaxed,
        );
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
