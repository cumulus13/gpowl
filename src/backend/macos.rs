//! macOS GPUs from the I/O Registry (`ioreg`), no root and no private APIs.

use crate::model::{Gpu, Vendor};

fn quoted_number(line: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"=");
    let rest = &line[line.find(&needle)? + needle.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Parses `ioreg -r -d 1 -w 0 -c IOAccelerator`.
pub fn parse_ioreg(output: &str, system_memory: Option<u64>) -> Vec<Gpu> {
    let mut gpus: Vec<Gpu> = Vec::new();
    for line in output.lines() {
        if line.starts_with("+-o ") {
            gpus.push(Gpu {
                id: format!("ioreg-{}", gpus.len()),
                name: "GPU".into(),
                backend: "ioreg".into(),
                ..Gpu::default()
            });
            continue;
        }
        let Some(gpu) = gpus.last_mut() else { continue };
        let trimmed = line.trim_start_matches([' ', '|']);
        if let Some(model) = trimmed.strip_prefix("\"model\" = ") {
            gpu.name = model
                .trim_matches(|c| c == '"' || c == '<' || c == '>')
                .to_string();
            gpu.vendor = if gpu.name.starts_with("Apple") {
                Vendor::Apple
            } else if gpu.name.contains("AMD") || gpu.name.contains("Radeon") {
                Vendor::Amd
            } else if gpu.name.contains("Intel") {
                Vendor::Intel
            } else if gpu.name.contains("NVIDIA") {
                Vendor::Nvidia
            } else {
                Vendor::Unknown
            };
        } else if trimmed.starts_with("\"PerformanceStatistics\"") {
            gpu.utilization =
                quoted_number(trimmed, "Device Utilization %").map(|v| v.min(100) as f32);
            gpu.temperature_c = quoted_number(trimmed, "Temperature(C)").map(|v| v as f32);
            gpu.memory_used = quoted_number(trimmed, "In use system memory")
                .or_else(|| quoted_number(trimmed, "vramUsedBytes"));
        }
    }
    for gpu in &mut gpus {
        // Unified memory: the GPU can address system RAM.
        if gpu.vendor == Vendor::Apple {
            gpu.memory_total = system_memory;
        }
    }
    gpus
}

#[cfg(target_os = "macos")]
pub struct IoRegBackend;

#[cfg(target_os = "macos")]
impl super::Backend for IoRegBackend {
    fn name(&self) -> &'static str {
        "ioreg"
    }

    fn sample(&mut self) -> Result<Vec<Gpu>, super::BackendError> {
        let output = std::process::Command::new("/usr/sbin/ioreg")
            .args(["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"])
            .output()
            .map_err(|e| super::BackendError::Sample(format!("ioreg: {e}")))?;
        if !output.status.success() {
            return Err(super::BackendError::Sample(format!(
                "ioreg exited with {}",
                output.status
            )));
        }
        let memory = sysinfo::System::new().ok().map(|mut system| {
            system.refresh_memory();
            system.total_memory()
        });
        Ok(parse_ioreg(
            &String::from_utf8_lossy(&output.stdout),
            memory,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apple_silicon_output() {
        let sample = "+-o AGXAcceleratorG14X  <class AGXAcceleratorG14X>\n  | {\n  |   \"model\" = \"Apple M2 Pro\"\n  |   \"PerformanceStatistics\" = {\"In use system memory\"=1048576,\"Device Utilization %\"=17}\n  | }\n";
        let gpus = parse_ioreg(sample, Some(2_097_152));
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].name, "Apple M2 Pro");
        assert_eq!(gpus[0].utilization, Some(17.0));
        assert_eq!(gpus[0].memory_percent(), Some(50.0));
    }
}
