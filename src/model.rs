//! Vendor-neutral telemetry types. Every metric a platform may be unable to
//! report is an `Option`: gpowl never substitutes zero for "unknown".

use serde::{Deserialize, Serialize};

/// Hardware vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    Qualcomm,
    #[default]
    Unknown,
}

impl Vendor {
    /// Maps a PCI vendor identifier.
    pub fn from_pci(id: u32) -> Self {
        match id {
            0x10de => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            0x106b => Self::Apple,
            0x5143 | 0x17cb => Self::Qualcomm,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Apple => "Apple",
            Self::Qualcomm => "Qualcomm",
            Self::Unknown => "Unknown",
        }
    }
}

/// How a process uses the GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProcessKind {
    Compute,
    Graphics,
    Mixed,
    #[default]
    Unknown,
}

/// A process holding GPU resources.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuProcess {
    pub pid: u32,
    pub name: String,
    pub user: Option<String>,
    pub kind: ProcessKind,
    pub memory_bytes: Option<u64>,
    pub gpu_percent: Option<f32>,
}

/// Telemetry for one adapter at one instant.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Gpu {
    /// Stable identifier within a run (UUID, PCI address or adapter LUID).
    pub id: String,
    pub name: String,
    pub vendor: Vendor,
    /// Backend that produced the data.
    pub backend: String,
    pub driver: Option<String>,
    /// PCI address as `dddd:bb:dd.f`, lowercase.
    pub pci_bus_id: Option<String>,
    pub pci_device_id: Option<u32>,
    pub utilization: Option<f32>,
    pub memory_controller: Option<f32>,
    pub encoder: Option<f32>,
    pub decoder: Option<f32>,
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
    pub shared_memory_used: Option<u64>,
    pub temperature_c: Option<f32>,
    pub fan_percent: Option<f32>,
    pub fan_rpm: Option<u32>,
    pub power_watts: Option<f32>,
    pub power_limit_watts: Option<f32>,
    pub clock_mhz: Option<u32>,
    pub memory_clock_mhz: Option<u32>,
    pub pcie_generation: Option<u32>,
    pub pcie_width: Option<u32>,
    pub pcie_rx_kbps: Option<u64>,
    pub pcie_tx_kbps: Option<u64>,
    pub throttle_reasons: Vec<String>,
    pub processes: Vec<GpuProcess>,
}

impl Gpu {
    /// Dedicated memory use in percent, when both values are known.
    pub fn memory_percent(&self) -> Option<f32> {
        match (self.memory_used, self.memory_total) {
            (Some(used), Some(total)) if total > 0 => {
                Some((used as f64 / total as f64 * 100.0).min(100.0) as f32)
            }
            _ => None,
        }
    }
}

/// Severity of an [`Alert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Warning,
    Critical,
}

/// A threshold breach that persisted long enough to matter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub gpu_id: String,
    pub severity: Severity,
    pub message: String,
}

/// Everything known about the machine's GPUs at one instant.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub timestamp_ms: u64,
    pub host: String,
    pub os: String,
    pub interval_ms: u64,
    pub gpus: Vec<Gpu>,
    pub alerts: Vec<Alert>,
    /// Non-fatal problems: missing drivers, failing backends.
    pub warnings: Vec<String>,
}
