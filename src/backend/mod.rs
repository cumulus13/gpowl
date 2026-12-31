//! Telemetry sources and the logic that combines them.

pub mod linux;
pub mod macos;
pub mod mock;
#[cfg(feature = "nvidia")]
pub mod nvidia;
pub mod wddm;
#[cfg(windows)]
pub mod windows;

use crate::model::Gpu;

#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("backend unavailable: {0}")]
    Unavailable(String),
    #[error("sampling failed: {0}")]
    Sample(String),
}

/// A source of GPU telemetry. Implementations should report a metric they
/// cannot read as `None` instead of failing the whole sample.
pub trait Backend: Send {
    fn name(&self) -> &'static str;
    fn sample(&mut self) -> Result<Vec<Gpu>, BackendError>;
}

/// The backends usable on this machine, in priority order.
pub struct Detection {
    pub backends: Vec<Box<dyn Backend>>,
    pub warnings: Vec<String>,
}

/// Simulated GPUs, for trying gpowl or developing without hardware.
pub fn demo() -> Detection {
    Detection {
        backends: vec![Box::new(mock::MockBackend::default())],
        warnings: Vec::new(),
    }
}

/// Probes the host. Vendor libraries come first because they are the richest.
pub fn detect() -> Detection {
    #[allow(unused_mut)]
    let mut found = Detection {
        backends: Vec::new(),
        warnings: Vec::new(),
    };

    #[cfg(feature = "nvidia")]
    match nvidia::NvmlBackend::new() {
        Ok(b) => found.backends.push(Box::new(b)),
        Err(e) => found.warnings.push(format!("NVML: {e}")),
    }

    #[cfg(windows)]
    match windows::WddmBackend::new() {
        Ok(b) => found.backends.push(Box::new(b)),
        Err(e) => found.warnings.push(format!("WDDM: {e}")),
    }

    #[cfg(target_os = "linux")]
    found.backends.push(Box::new(linux::SysfsBackend::system()));

    #[cfg(target_os = "macos")]
    found.backends.push(Box::new(macos::IoRegBackend));

    found
}

/// Folds `secondary` into `primary`. An adapter seen by both is matched on PCI
/// address, or else on PCI device id; missing values are filled in and nothing
/// the primary reported is overwritten.
pub fn merge(primary: &mut Vec<Gpu>, secondary: Vec<Gpu>) {
    let mut claimed = vec![false; primary.len()];
    for other in secondary {
        let matched = primary
            .iter()
            .enumerate()
            .take(claimed.len())
            .find(|(i, p)| !claimed[*i] && same_adapter(p, &other))
            .map(|(i, _)| i);
        match matched {
            Some(i) => {
                claimed[i] = true;
                fill(&mut primary[i], other);
            }
            None => primary.push(other),
        }
    }
}

fn same_adapter(a: &Gpu, b: &Gpu) -> bool {
    match (&a.pci_bus_id, &b.pci_bus_id) {
        (Some(x), Some(y)) => x == y,
        _ => a.pci_device_id.is_some() && a.pci_device_id == b.pci_device_id,
    }
}

fn fill(into: &mut Gpu, from: Gpu) {
    macro_rules! take {
        ($($field:ident),*) => {$( if into.$field.is_none() { into.$field = from.$field; } )*};
    }
    take!(
        driver,
        utilization,
        memory_controller,
        encoder,
        decoder,
        memory_used,
        memory_total,
        shared_memory_used,
        temperature_c,
        fan_percent,
        fan_rpm,
        power_watts,
        power_limit_watts,
        clock_mhz,
        memory_clock_mhz
    );
    for process in from.processes {
        match into.processes.iter_mut().find(|p| p.pid == process.pid) {
            Some(p) => {
                p.memory_bytes = p.memory_bytes.or(process.memory_bytes);
                p.gpu_percent = p.gpu_percent.or(process.gpu_percent);
            }
            // WDDM lists every process with a handle; keep only real users.
            None if process.memory_bytes.unwrap_or(0) > 0
                || process.gpu_percent.unwrap_or(0.0) > 0.0 =>
            {
                into.processes.push(process)
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GpuProcess;

    fn gpu(id: &str, device: u32) -> Gpu {
        Gpu {
            id: id.into(),
            pci_device_id: Some(device),
            ..Gpu::default()
        }
    }

    #[test]
    fn fills_gaps_without_overwriting_and_appends_unknown_adapters() {
        let mut first = gpu("nv", 1);
        first.utilization = Some(10.0);
        first.processes = vec![GpuProcess {
            pid: 7,
            ..GpuProcess::default()
        }];
        let mut twin = gpu("luid", 1);
        twin.utilization = Some(99.0);
        twin.shared_memory_used = Some(5);
        twin.processes = vec![GpuProcess {
            pid: 7,
            memory_bytes: Some(42),
            ..GpuProcess::default()
        }];
        let mut list = vec![first];
        merge(&mut list, vec![twin, gpu("igpu", 2)]);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].utilization, Some(10.0));
        assert_eq!(list[0].shared_memory_used, Some(5));
        assert_eq!(list[0].processes[0].memory_bytes, Some(42));
    }

    #[test]
    fn identical_cards_are_matched_one_to_one() {
        let mut list = vec![gpu("a", 1), gpu("b", 1)];
        merge(&mut list, vec![gpu("x", 1), gpu("y", 1)]);
        assert_eq!(list.len(), 2);
    }
}
