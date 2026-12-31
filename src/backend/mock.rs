//! Deterministic simulated hardware.

use super::{Backend, BackendError};
use crate::model::{Gpu, GpuProcess, ProcessKind, Vendor};

#[derive(Debug, Default)]
pub struct MockBackend {
    tick: u64,
}

impl Backend for MockBackend {
    fn name(&self) -> &'static str {
        "demo"
    }

    fn sample(&mut self) -> Result<Vec<Gpu>, BackendError> {
        self.tick = self.tick.wrapping_add(1);
        let t = self.tick as f32 / 9.0;
        let make = |index: u32, name: &str, vendor, total_gib: u64, phase: f32| {
            let load =
                (50.0 + 38.0 * (t + phase).sin() + 9.0 * (t * 3.1 + phase).sin()).clamp(0.0, 100.0);
            let total = total_gib << 30;
            let used = (total as f64 * f64::from(0.25 + load / 160.0)) as u64;
            Gpu {
                id: format!("demo-{index}"),
                name: name.to_string(),
                vendor,
                backend: "demo".into(),
                driver: Some("simulated".into()),
                utilization: Some(load),
                memory_controller: Some(load * 0.6),
                encoder: Some((load - 70.0).max(0.0)),
                decoder: Some(0.0),
                memory_used: Some(used),
                memory_total: Some(total),
                temperature_c: Some(38.0 + load * 0.45),
                fan_percent: Some(25.0 + load * 0.6),
                power_watts: Some(30.0 + load * 2.9),
                power_limit_watts: Some(350.0),
                clock_mhz: Some(600 + (load * 19.0) as u32),
                memory_clock_mhz: Some(10_501),
                pcie_generation: Some(4),
                pcie_width: Some(16),
                processes: vec![
                    GpuProcess {
                        pid: 4_100 + index,
                        name: "python".into(),
                        user: Some("researcher".into()),
                        kind: ProcessKind::Compute,
                        memory_bytes: Some(used / 4 * 3),
                        gpu_percent: Some(load * 0.85),
                    },
                    GpuProcess {
                        pid: 980 + index,
                        name: "compositor".into(),
                        user: Some("desktop".into()),
                        kind: ProcessKind::Graphics,
                        memory_bytes: Some(used / 10),
                        gpu_percent: Some(load * 0.1),
                    },
                ],
                ..Gpu::default()
            }
        };
        Ok(vec![
            make(0, "Demo GeForce 24GB", Vendor::Nvidia, 24, 0.0),
            make(1, "Demo Radeon 16GB", Vendor::Amd, 16, 2.2),
        ])
    }
}
