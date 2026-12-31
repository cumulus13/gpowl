//! Bounded per-GPU time series.

use crate::model::Snapshot;
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};

/// One stored point.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Point {
    pub t: u64,
    pub utilization: Option<f32>,
    pub memory: Option<f32>,
    pub temperature: Option<f32>,
    pub power: Option<f32>,
}

/// Ring buffers keyed by GPU id. Series of GPUs that disappear are dropped.
#[derive(Debug, Clone, Default)]
pub struct History {
    capacity: usize,
    series: BTreeMap<String, VecDeque<Point>>,
}

impl History {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            series: BTreeMap::new(),
        }
    }

    pub fn push(&mut self, snapshot: &Snapshot) {
        self.series
            .retain(|id, _| snapshot.gpus.iter().any(|g| &g.id == id));
        for gpu in &snapshot.gpus {
            let queue = self.series.entry(gpu.id.clone()).or_default();
            while queue.len() >= self.capacity {
                queue.pop_front();
            }
            queue.push_back(Point {
                t: snapshot.timestamp_ms,
                utilization: gpu.utilization,
                memory: gpu.memory_percent(),
                temperature: gpu.temperature_c,
                power: gpu.power_watts,
            });
        }
    }

    pub fn get(&self, id: &str) -> Option<&VecDeque<Point>> {
        self.series.get(id)
    }

    pub fn all(&self) -> &BTreeMap<String, VecDeque<Point>> {
        &self.series
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Gpu;

    #[test]
    fn keeps_capacity_and_forgets_removed_gpus() {
        let mut history = History::new(3);
        let mut snapshot = Snapshot {
            gpus: vec![Gpu {
                id: "a".into(),
                ..Gpu::default()
            }],
            ..Snapshot::default()
        };
        for t in 0..10 {
            snapshot.timestamp_ms = t;
            history.push(&snapshot);
        }
        let series: Vec<u64> = history
            .get("a")
            .into_iter()
            .flatten()
            .map(|p| p.t)
            .collect();
        assert_eq!(series, [7, 8, 9]);
        snapshot.gpus.clear();
        history.push(&snapshot);
        assert!(history.get("a").is_none());
    }
}
