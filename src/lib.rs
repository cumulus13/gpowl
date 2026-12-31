//! **gpowl** is `htop` for GPUs.
//!
//! The library collects GPU telemetry through pluggable [`backend`]s, samples it
//! on a background thread ([`sampler`]) and exposes it to a terminal UI
//! (`tui`), exporters ([`export`]) and, with the `web` feature, an HTTP server.
//!
//! ```
//! use gpowl::{backend, sampler};
//!
//! let detection = backend::demo();
//! let snapshot = sampler::Collector::new(detection).collect(1000);
//! assert!(!snapshot.gpus.is_empty());
//! ```

pub mod alerts;
pub mod backend;
pub mod config;
pub mod export;
pub mod history;
pub mod model;
pub mod sampler;
pub mod tui;
#[cfg(feature = "web")]
pub mod web;
