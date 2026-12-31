//! NVIDIA GPUs through NVML, loaded at runtime (`nvml.dll` / `libnvidia-ml.so`).

use super::{Backend, BackendError};
use crate::model::{Gpu, GpuProcess, ProcessKind, Vendor};
use nvml_wrapper::bitmasks::device::ThrottleReasons;
use nvml_wrapper::enum_wrappers::device::{Clock, PcieUtilCounter, TemperatureSensor};
use nvml_wrapper::enums::device::UsedGpuMemory;
use nvml_wrapper::{Device, Nvml};
use std::collections::{BTreeMap, HashMap};

pub struct NvmlBackend {
    nvml: Nvml,
    /// Last process-utilization timestamp seen per device index.
    seen: HashMap<u32, u64>,
}

impl NvmlBackend {
    pub fn new() -> Result<Self, BackendError> {
        let nvml = Nvml::init().map_err(|e| BackendError::Unavailable(e.to_string()))?;
        Ok(Self {
            nvml,
            seen: HashMap::new(),
        })
    }
}

impl Backend for NvmlBackend {
    fn name(&self) -> &'static str {
        "nvml"
    }

    fn sample(&mut self) -> Result<Vec<Gpu>, BackendError> {
        let err = |e: nvml_wrapper::error::NvmlError| BackendError::Sample(e.to_string());
        let count = self.nvml.device_count().map_err(err)?;
        let driver = self.nvml.sys_driver_version().ok();
        let mut gpus = Vec::new();
        for index in 0..count {
            // One broken or fallen-off-the-bus card must not hide the others.
            let Ok(device) = self.nvml.device_by_index(index) else {
                continue;
            };
            let since = self.seen.get(&index).copied();
            let (mut gpu, newest) = read(&device, index, since);
            gpu.driver.clone_from(&driver);
            if let Some(ts) = newest {
                self.seen.insert(index, ts);
            }
            gpus.push(gpu);
        }
        Ok(gpus)
    }
}

fn read(d: &Device<'_>, index: u32, since: Option<u64>) -> (Gpu, Option<u64>) {
    let memory = d.memory_info().ok();
    let rates = d.utilization_rates().ok();
    let pci = d.pci_info().ok();
    let (processes, newest) = processes(d, since);
    let gpu = Gpu {
        id: d.uuid().unwrap_or_else(|_| format!("nvml-{index}")),
        name: d.name().unwrap_or_else(|_| format!("NVIDIA GPU {index}")),
        vendor: Vendor::Nvidia,
        backend: "nvml".into(),
        pci_bus_id: pci
            .as_ref()
            .map(|p| format!("{:04x}:{:02x}:{:02x}.0", p.domain, p.bus, p.device)),
        // NVML packs device id in the upper 16 bits.
        pci_device_id: pci.as_ref().map(|p| p.pci_device_id >> 16),
        utilization: rates.as_ref().map(|r| r.gpu as f32),
        memory_controller: rates.as_ref().map(|r| r.memory as f32),
        encoder: d.encoder_utilization().ok().map(|u| u.utilization as f32),
        decoder: d.decoder_utilization().ok().map(|u| u.utilization as f32),
        memory_used: memory.as_ref().map(|m| m.used),
        memory_total: memory.as_ref().map(|m| m.total),
        temperature_c: d.temperature(TemperatureSensor::Gpu).ok().map(|t| t as f32),
        fan_percent: d.fan_speed(0).ok().map(|f| f as f32),
        power_watts: d.power_usage().ok().map(|mw| mw as f32 / 1000.0),
        power_limit_watts: d.enforced_power_limit().ok().map(|mw| mw as f32 / 1000.0),
        clock_mhz: d.clock_info(Clock::Graphics).ok(),
        memory_clock_mhz: d.clock_info(Clock::Memory).ok(),
        pcie_generation: d.current_pcie_link_gen().ok(),
        pcie_width: d.current_pcie_link_width().ok(),
        pcie_rx_kbps: d
            .pcie_throughput(PcieUtilCounter::Receive)
            .ok()
            .map(u64::from),
        pcie_tx_kbps: d.pcie_throughput(PcieUtilCounter::Send).ok().map(u64::from),
        throttle_reasons: d
            .current_throttle_reasons()
            .map(throttle_labels)
            .unwrap_or_default(),
        processes,
        ..Gpu::default()
    };
    (gpu, newest)
}

fn throttle_labels(reasons: ThrottleReasons) -> Vec<String> {
    [
        (ThrottleReasons::SW_POWER_CAP, "power cap"),
        (ThrottleReasons::HW_SLOWDOWN, "hardware slowdown"),
        (ThrottleReasons::SW_THERMAL_SLOWDOWN, "thermal (software)"),
        (ThrottleReasons::HW_THERMAL_SLOWDOWN, "thermal (hardware)"),
        (ThrottleReasons::HW_POWER_BRAKE_SLOWDOWN, "power brake"),
    ]
    .iter()
    .filter(|(flag, _)| reasons.contains(*flag))
    .map(|(_, label)| (*label).to_string())
    .collect()
}

fn processes(d: &Device<'_>, since: Option<u64>) -> (Vec<GpuProcess>, Option<u64>) {
    let mut found: BTreeMap<u32, GpuProcess> = BTreeMap::new();
    let lists = [
        (d.running_compute_processes(), ProcessKind::Compute),
        (d.running_graphics_processes(), ProcessKind::Graphics),
    ];
    for (list, kind) in lists {
        for info in list.unwrap_or_default() {
            let memory = match info.used_gpu_memory {
                UsedGpuMemory::Used(bytes) => Some(bytes),
                UsedGpuMemory::Unavailable => None,
            };
            found
                .entry(info.pid)
                .and_modify(|p| {
                    if p.kind != kind {
                        p.kind = ProcessKind::Mixed;
                    }
                    p.memory_bytes = p.memory_bytes.max(memory);
                })
                .or_insert(GpuProcess {
                    pid: info.pid,
                    kind,
                    memory_bytes: memory,
                    ..GpuProcess::default()
                });
        }
    }
    // Not supported by every card or platform; absence is not an error.
    let mut newest = since;
    let mut latest: HashMap<u32, (u64, u32)> = HashMap::new();
    for s in d.process_utilization_stats(since).unwrap_or_default() {
        newest = newest.max(Some(s.timestamp));
        let slot = latest.entry(s.pid).or_insert((s.timestamp, s.sm_util));
        if s.timestamp >= slot.0 {
            *slot = (s.timestamp, s.sm_util);
        }
    }
    for (pid, (_, util)) in latest {
        if let Some(p) = found.get_mut(&pid) {
            p.gpu_percent = Some(util.min(100) as f32);
        }
    }
    (found.into_values().collect(), newest)
}
