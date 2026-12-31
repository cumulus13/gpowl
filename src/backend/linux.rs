//! AMD, Intel and other DRM GPUs on Linux via sysfs, plus per-process usage
//! from `/proc/<pid>/fdinfo`. Roots are injectable so tests use fixtures.

use super::{Backend, BackendError};
use crate::model::{Gpu, GpuProcess, ProcessKind, Vendor};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub struct SysfsBackend {
    sys: PathBuf,
    proc: PathBuf,
    /// Cumulative engine nanoseconds per (pci, pid, client, engine).
    previous: HashMap<(String, u32, u64, String), u64>,
    last: Option<Instant>,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct FdInfo {
    pub pci: String,
    pub client: u64,
    pub engines: Vec<(String, u64)>,
    pub vram_bytes: Option<u64>,
}

/// Parses the kernel's `drm-*` fdinfo keys.
pub(crate) fn parse_fdinfo(text: &str) -> Option<FdInfo> {
    let mut info = FdInfo::default();
    let mut client = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let mut words = value.split_whitespace();
        let Some(first) = words.next() else { continue };
        let unit = words.next();
        if key == "drm-pdev" {
            info.pci = first.to_ascii_lowercase();
        } else if key == "drm-client-id" {
            client = first.parse().ok();
        } else if key == "drm-memory-vram" || key == "drm-total-vram" || key == "drm-total-vram0" {
            let scale = match unit {
                Some("KiB") => 1 << 10,
                Some("MiB") => 1 << 20,
                _ => 1,
            };
            info.vram_bytes = first.parse::<u64>().ok().map(|v| v.saturating_mul(scale));
        } else if let Some(engine) = key.strip_prefix("drm-engine-") {
            if let (false, Ok(ns)) = (engine.starts_with("capacity-"), first.parse()) {
                info.engines.push((engine.to_string(), ns));
            }
        }
    }
    info.client = client?;
    (!info.pci.is_empty()).then_some(info)
}

fn text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

fn number(path: &Path) -> Option<u64> {
    text(path)?.parse().ok()
}

fn hex_id(path: &Path) -> Option<u32> {
    u32::from_str_radix(text(path)?.trim_start_matches("0x"), 16).ok()
}

impl SysfsBackend {
    pub fn system() -> Self {
        Self::new("/sys", "/proc")
    }

    pub fn new(sys: impl Into<PathBuf>, proc: impl Into<PathBuf>) -> Self {
        Self {
            sys: sys.into(),
            proc: proc.into(),
            previous: HashMap::new(),
            last: None,
        }
    }

    fn cards(&self) -> Vec<(String, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(self.sys.join("class/drm")) else {
            return Vec::new();
        };
        let mut cards: Vec<(u32, String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                // "card0" but not connectors such as "card0-HDMI-A-1".
                let index = name.strip_prefix("card")?.parse().ok()?;
                Some((index, name, e.path()))
            })
            .collect();
        cards.sort();
        cards.into_iter().map(|(_, n, p)| (n, p)).collect()
    }

    fn read_card(name: &str, card: &Path) -> Option<Gpu> {
        let device = card.join("device");
        let vendor_id = hex_id(&device.join("vendor"))?;
        let uevent = text(&device.join("uevent")).unwrap_or_default();
        let field = |key: &str| {
            uevent
                .lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .map(str::to_string)
        };
        let vendor = Vendor::from_pci(vendor_id);
        let device_id = hex_id(&device.join("device"));
        let pci = field("PCI_SLOT_NAME").map(|s| s.to_ascii_lowercase());
        let product = text(&device.join("product_name")).filter(|s| !s.is_empty());
        let mut gpu = Gpu {
            id: pci.clone().unwrap_or_else(|| name.to_string()),
            name: product.unwrap_or_else(|| match device_id {
                Some(d) => format!("{} GPU [{d:04x}]", vendor.label()),
                None => format!("{} GPU", vendor.label()),
            }),
            vendor,
            backend: "sysfs".into(),
            driver: field("DRIVER"),
            pci_bus_id: pci,
            pci_device_id: device_id,
            utilization: number(&device.join("gpu_busy_percent")).map(|v| v.min(100) as f32),
            memory_controller: number(&device.join("mem_busy_percent")).map(|v| v.min(100) as f32),
            memory_used: number(&device.join("mem_info_vram_used")),
            memory_total: number(&device.join("mem_info_vram_total")),
            shared_memory_used: number(&device.join("mem_info_gtt_used")),
            clock_mhz: number(&card.join("gt_cur_freq_mhz")).map(|v| v as u32),
            ..Gpu::default()
        };
        for hwmon in std::fs::read_dir(device.join("hwmon"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let h = hwmon.path();
            let read = |file: &str| number(&h.join(file));
            gpu.temperature_c = read("temp1_input").map(|v| v as f32 / 1000.0);
            gpu.power_watts = read("power1_average")
                .or_else(|| read("power1_input"))
                .map(|v| v as f32 / 1_000_000.0);
            gpu.power_limit_watts = read("power1_cap").map(|v| v as f32 / 1_000_000.0);
            gpu.fan_rpm = read("fan1_input").map(|v| v as u32);
            gpu.fan_percent = read("pwm1").map(|v| (v as f32 / 255.0 * 100.0).min(100.0));
            gpu.clock_mhz = read("freq1_input")
                .map(|v| (v / 1_000_000) as u32)
                .or(gpu.clock_mhz);
            gpu.memory_clock_mhz = read("freq2_input").map(|v| (v / 1_000_000) as u32);
        }
        Some(gpu)
    }

    /// Attaches processes. Unreadable `/proc` entries (other users' processes
    /// without privileges) are skipped silently.
    fn attach_processes(&mut self, gpus: &mut [Gpu]) {
        let now = Instant::now();
        let elapsed = self.last.map(|t| now.duration_since(t).as_nanos() as f64);
        self.last = Some(now);
        let mut current = HashMap::new();
        let mut clients = HashSet::new();
        // pci -> pid -> (vram, engine -> busy ns)
        type Usage = (Option<u64>, BTreeMap<String, u64>);
        let mut usage: HashMap<String, BTreeMap<u32, Usage>> = HashMap::new();

        for entry in std::fs::read_dir(&self.proc)
            .into_iter()
            .flatten()
            .flatten()
        {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            let Ok(fds) = std::fs::read_dir(entry.path().join("fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                // Only open DRM nodes; reading every fdinfo would be wasteful.
                let is_drm = std::fs::read_link(fd.path()).is_ok_and(|t| t.starts_with("/dev/dri"));
                if !is_drm {
                    continue;
                }
                let path = entry.path().join("fdinfo").join(fd.file_name());
                let Some(info) = text(&path).and_then(|t| parse_fdinfo(&t)) else {
                    continue;
                };
                // Duplicated descriptors report the same client twice.
                if !clients.insert((info.pci.clone(), info.client)) {
                    continue;
                }
                let slot = usage
                    .entry(info.pci.clone())
                    .or_default()
                    .entry(pid)
                    .or_default();
                if let Some(v) = info.vram_bytes {
                    slot.0 = Some(slot.0.unwrap_or(0).saturating_add(v));
                }
                for (engine, ns) in info.engines {
                    let key = (info.pci.clone(), pid, info.client, engine.clone());
                    if let Some(old) = self.previous.get(&key) {
                        *slot.1.entry(engine).or_default() += ns.saturating_sub(*old);
                    }
                    current.insert(key, ns);
                }
            }
        }
        self.previous = current;

        for gpu in gpus {
            let Some(found) = gpu.pci_bus_id.as_ref().and_then(|p| usage.remove(p)) else {
                continue;
            };
            let mut engines_total: BTreeMap<String, f64> = BTreeMap::new();
            for (pid, (memory, engines)) in found {
                let percent = elapsed.filter(|e| *e > 0.0).map(|e| {
                    let mut best = 0.0f64;
                    for (engine, busy) in &engines {
                        let p = *busy as f64 / e * 100.0;
                        best = best.max(p);
                        *engines_total.entry(engine.clone()).or_default() += p;
                    }
                    best.min(100.0) as f32
                });
                gpu.processes.push(GpuProcess {
                    pid,
                    kind: if engines.contains_key("compute") {
                        ProcessKind::Compute
                    } else {
                        ProcessKind::Graphics
                    },
                    memory_bytes: memory,
                    gpu_percent: percent,
                    ..GpuProcess::default()
                });
            }
            // Intel exposes no busy percentage in sysfs; derive it from clients.
            if gpu.utilization.is_none() && elapsed.is_some() {
                gpu.utilization = Some(
                    engines_total
                        .values()
                        .fold(0.0f64, |a, b| a.max(*b))
                        .min(100.0) as f32,
                );
            }
        }
    }
}

impl Backend for SysfsBackend {
    fn name(&self) -> &'static str {
        "sysfs"
    }

    fn sample(&mut self) -> Result<Vec<Gpu>, BackendError> {
        let mut gpus: Vec<Gpu> = self
            .cards()
            .iter()
            .filter_map(|(name, path)| Self::read_card(name, path))
            .collect();
        self.attach_processes(&mut gpus);
        Ok(gpus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fdinfo() {
        let text = "pos:\t0\ndrm-driver:\tamdgpu\ndrm-pdev:\t0000:03:00.0\ndrm-client-id:\t7\n\
                    drm-engine-gfx:\t1000 ns\ndrm-engine-capacity-gfx:\t1\ndrm-memory-vram:\t2048 KiB\n";
        let info = parse_fdinfo(text).unwrap_or_default();
        assert_eq!(info.client, 7);
        assert_eq!(info.vram_bytes, Some(2 << 20));
        assert_eq!(info.engines, [("gfx".to_string(), 1000)]);
        assert_eq!(parse_fdinfo("pos: 0"), None);
    }

    #[test]
    fn reads_a_sysfs_fixture() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let device = root.path().join("class/drm/card0/device");
        let hwmon = device.join("hwmon/hwmon3");
        std::fs::create_dir_all(&hwmon)?;
        std::fs::create_dir_all(root.path().join("class/drm/card0-DP-1"))?;
        for (file, value) in [
            ("vendor", "0x1002\n"),
            ("device", "0x73bf\n"),
            ("uevent", "DRIVER=amdgpu\nPCI_SLOT_NAME=0000:03:00.0\n"),
            ("gpu_busy_percent", "37\n"),
            ("mem_info_vram_used", "1024\n"),
            ("mem_info_vram_total", "4096\n"),
        ] {
            std::fs::write(device.join(file), value)?;
        }
        std::fs::write(hwmon.join("temp1_input"), "54000\n")?;
        std::fs::write(hwmon.join("power1_average"), "120000000\n")?;

        let mut backend = SysfsBackend::new(root.path(), root.path().join("proc"));
        let gpus = backend.sample().unwrap_or_default();
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].vendor, Vendor::Amd);
        assert_eq!(gpus[0].utilization, Some(37.0));
        assert_eq!(gpus[0].temperature_c, Some(54.0));
        assert_eq!(gpus[0].power_watts, Some(120.0));
        assert_eq!(gpus[0].memory_percent(), Some(25.0));
        Ok(())
    }
}
