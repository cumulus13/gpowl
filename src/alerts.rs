//! Threshold alerts with a "sustained for N samples" filter to avoid flapping.

use crate::config::AlertConfig;
use crate::model::{Alert, Gpu, Severity};
use std::collections::HashMap;

#[derive(Debug, Default)]
struct Streak {
    temperature: u32,
    memory: u32,
}

/// Stateful alert evaluator.
#[derive(Debug)]
pub struct AlertEngine {
    config: AlertConfig,
    streaks: HashMap<String, Streak>,
}

impl AlertEngine {
    pub fn new(config: AlertConfig) -> Self {
        Self {
            config,
            streaks: HashMap::new(),
        }
    }

    pub fn evaluate(&mut self, gpus: &[Gpu]) -> Vec<Alert> {
        self.streaks
            .retain(|id, _| gpus.iter().any(|g| &g.id == id));
        let cfg = &self.config;
        let need = cfg.sustain_samples.max(1);
        let mut alerts = Vec::new();
        for gpu in gpus {
            let streak = self.streaks.entry(gpu.id.clone()).or_default();

            let temp = gpu.temperature_c.filter(|t| *t >= cfg.temperature_c);
            streak.temperature = temp.map_or(0, |_| streak.temperature.saturating_add(1));
            if let Some(t) = temp.filter(|_| streak.temperature >= need) {
                let severity = if t >= cfg.temperature_c + 10.0 {
                    Severity::Critical
                } else {
                    Severity::Warning
                };
                alerts.push(Alert {
                    gpu_id: gpu.id.clone(),
                    severity,
                    message: format!("{}: temperature {t:.0} °C", gpu.name),
                });
            }

            let mem = gpu.memory_percent().filter(|m| *m >= cfg.memory_percent);
            streak.memory = mem.map_or(0, |_| streak.memory.saturating_add(1));
            if let Some(m) = mem.filter(|_| streak.memory >= need) {
                alerts.push(Alert {
                    gpu_id: gpu.id.clone(),
                    severity: Severity::Warning,
                    message: format!("{}: memory {m:.0}% full", gpu.name),
                });
            }
        }
        alerts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_sustained_breach_and_resets() {
        let mut engine = AlertEngine::new(AlertConfig {
            temperature_c: 80.0,
            memory_percent: 95.0,
            sustain_samples: 3,
        });
        let hot = [Gpu {
            id: "g".into(),
            temperature_c: Some(91.0),
            ..Gpu::default()
        }];
        assert!(engine.evaluate(&hot).is_empty());
        assert!(engine.evaluate(&hot).is_empty());
        let alerts = engine.evaluate(&hot);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, Severity::Critical);
        assert!(engine
            .evaluate(&[Gpu {
                id: "g".into(),
                ..Gpu::default()
            }])
            .is_empty());
        assert!(engine.evaluate(&hot).is_empty());
    }
}
