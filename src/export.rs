//! Table, CSV and Prometheus renderings of a [`Snapshot`].

use crate::model::{Gpu, Snapshot};
use std::fmt::Write;

pub fn bytes(value: u64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    const MIB: f64 = (1u64 << 20) as f64;
    let v = value as f64;
    if v >= GIB {
        format!("{:.1} GiB", v / GIB)
    } else {
        format!("{:.0} MiB", v / MIB)
    }
}

/// Formats an optional metric, `-` when unknown.
pub fn metric(value: Option<f32>, unit: &str) -> String {
    value.map_or_else(|| "-".into(), |v| format!("{v:.0}{unit}"))
}

/// Removes control characters so names from the OS cannot inject terminal
/// escape sequences.
pub fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

pub fn table(snapshot: &Snapshot, processes: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<3} {:<34} {:>5} {:>21} {:>6} {:>7}",
        "#", "GPU", "UTIL", "MEMORY", "TEMP", "POWER"
    );
    for (i, g) in snapshot.gpus.iter().enumerate() {
        let memory = match (g.memory_used, g.memory_total) {
            (Some(u), Some(t)) => format!("{} / {}", bytes(u), bytes(t)),
            (Some(u), None) => bytes(u),
            _ => "-".into(),
        };
        let name: String = clean(&g.name).chars().take(34).collect();
        let _ = writeln!(
            out,
            "{i:<3} {name:<34} {:>5} {memory:>21} {:>6} {:>7}",
            metric(g.utilization, "%"),
            metric(g.temperature_c, "°C"),
            metric(g.power_watts, "W"),
        );
    }
    if processes {
        let _ = writeln!(
            out,
            "\n{:<3} {:>8} {:<28} {:>10} {:>5}",
            "#", "PID", "PROCESS", "MEMORY", "UTIL"
        );
        for (i, g) in snapshot.gpus.iter().enumerate() {
            for p in &g.processes {
                let name: String = clean(&p.name).chars().take(28).collect();
                let _ = writeln!(
                    out,
                    "{i:<3} {:>8} {name:<28} {:>10} {:>5}",
                    p.pid,
                    p.memory_bytes.map_or_else(|| "-".into(), bytes),
                    metric(p.gpu_percent, "%"),
                );
            }
        }
    }
    for w in &snapshot.warnings {
        let _ = writeln!(out, "warning: {}", clean(w));
    }
    out
}

pub const CSV_HEADER: &str = "timestamp_ms,gpu_id,name,vendor,utilization_percent,memory_used_bytes,memory_total_bytes,temperature_c,power_watts,fan_percent,clock_mhz";

fn csv_field(value: &str) -> String {
    let mut v = clean(value);
    // Stop spreadsheets from evaluating a device name as a formula.
    if v.starts_with(['=', '+', '-', '@']) {
        v.insert(0, '\'');
    }
    if v.contains([',', '"']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

fn opt<T: ToString>(value: Option<T>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

/// One row per GPU, without the header.
pub fn csv_rows(s: &Snapshot) -> String {
    let mut out = String::new();
    for g in &s.gpus {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{},{},{},{},{}",
            s.timestamp_ms,
            csv_field(&g.id),
            csv_field(&g.name),
            g.vendor.label(),
            opt(g.utilization),
            opt(g.memory_used),
            opt(g.memory_total),
            opt(g.temperature_c),
            opt(g.power_watts),
            opt(g.fan_percent),
            opt(g.clock_mhz),
        );
    }
    out
}

fn label(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

type Extract = fn(&Gpu) -> Option<f64>;

/// Prometheus text exposition format. Unknown values are omitted.
pub fn prometheus(s: &Snapshot) -> String {
    let families: [(&str, &str, Extract); 8] = [
        ("utilization_ratio", "GPU utilization (0-1).", |g| {
            g.utilization.map(|v| f64::from(v) / 100.0)
        }),
        ("memory_used_bytes", "Dedicated memory in use.", |g| {
            g.memory_used.map(|v| v as f64)
        }),
        ("memory_total_bytes", "Dedicated memory size.", |g| {
            g.memory_total.map(|v| v as f64)
        }),
        ("temperature_celsius", "GPU temperature.", |g| {
            g.temperature_c.map(f64::from)
        }),
        ("power_watts", "Power draw.", |g| {
            g.power_watts.map(f64::from)
        }),
        ("fan_speed_ratio", "Fan speed (0-1).", |g| {
            g.fan_percent.map(|v| f64::from(v) / 100.0)
        }),
        ("clock_hertz", "Graphics clock.", |g| {
            g.clock_mhz.map(|v| f64::from(v) * 1e6)
        }),
        ("processes", "Processes using the GPU.", |g| {
            Some(g.processes.len() as f64)
        }),
    ];
    let mut out = String::new();
    let _ = writeln!(out, "# HELP gpowl_gpu_info Static adapter information.");
    let _ = writeln!(out, "# TYPE gpowl_gpu_info gauge");
    for g in &s.gpus {
        let _ = writeln!(
            out,
            "gpowl_gpu_info{{gpu=\"{}\",name=\"{}\",vendor=\"{}\",backend=\"{}\"}} 1",
            label(&g.id),
            label(&g.name),
            g.vendor.label(),
            label(&g.backend)
        );
    }
    for (name, help, extract) in families {
        let _ = writeln!(out, "# HELP gpowl_gpu_{name} {help}");
        let _ = writeln!(out, "# TYPE gpowl_gpu_{name} gauge");
        for g in &s.gpus {
            if let Some(v) = extract(g) {
                let _ = writeln!(out, "gpowl_gpu_{name}{{gpu=\"{}\"}} {v}", label(&g.id));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Snapshot {
        Snapshot {
            gpus: vec![Gpu {
                id: "a".into(),
                name: "=Evil, \"GPU\"\x1b[2J".into(),
                utilization: Some(50.0),
                ..Gpu::default()
            }],
            ..Snapshot::default()
        }
    }

    #[test]
    fn csv_is_quoted_and_formula_safe() {
        assert!(csv_rows(&sample()).contains("\"'=Evil, \"\"GPU\"\"[2J\""));
    }

    #[test]
    fn prometheus_omits_unknown_values_and_escapes() {
        let text = prometheus(&sample());
        assert!(text.contains("gpowl_gpu_utilization_ratio{gpu=\"a\"} 0.5"));
        assert!(text.contains("\\\"GPU\\\""));
        assert!(!text.contains("gpowl_gpu_power_watts{"));
    }

    #[test]
    fn table_strips_escape_sequences() {
        assert!(!table(&sample(), true).contains('\x1b'));
    }
}
