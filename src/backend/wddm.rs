//! Platform-independent parsing and aggregation of Windows "GPU Engine"
//! performance counters. Kept apart from the FFI so it is testable anywhere.

use std::collections::{BTreeMap, HashMap};

/// A parsed counter instance such as
/// `pid_4_luid_0x00000000_0x0000D3B5_phys_0_eng_0_engtype_3D`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    pub pid: Option<u32>,
    pub luid: (u32, u32),
    pub engine: Option<u32>,
    pub engine_type: Option<String>,
}

fn hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?, 16).ok()
}

pub fn parse_instance(name: &str) -> Option<Instance> {
    let (head, engine_type) = match name.split_once("_engtype_") {
        Some((h, t)) => (h, Some(t.to_string())),
        None => (name, None),
    };
    let parts: Vec<&str> = head.split('_').collect();
    let after = |key: &str| {
        parts
            .iter()
            .position(|p| *p == key)
            .and_then(|i| parts.get(i + 1).copied())
    };
    let luid_at = parts.iter().position(|p| *p == "luid")?;
    Some(Instance {
        pid: after("pid").and_then(|v| v.parse().ok()),
        luid: (hex(parts.get(luid_at + 1)?)?, hex(parts.get(luid_at + 2)?)?),
        engine: after("eng").and_then(|v| v.parse().ok()),
        engine_type,
    })
}

/// Utilization of one adapter.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Load {
    pub total: f32,
    pub encode: Option<f32>,
    pub decode: Option<f32>,
    /// Busiest engine per process.
    pub processes: BTreeMap<u32, f32>,
}

/// Aggregates like Task Manager: sum processes per engine, then report the
/// busiest engine.
pub fn aggregate<'a>(
    samples: impl IntoIterator<Item = (&'a str, f64)>,
) -> HashMap<(u32, u32), Load> {
    let mut engines: HashMap<((u32, u32), u32, String), f64> = HashMap::new();
    let mut loads: HashMap<(u32, u32), Load> = HashMap::new();
    for (name, value) in samples {
        let Some(i) = parse_instance(name) else {
            continue;
        };
        let value = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        let kind = i.engine_type.unwrap_or_default();
        *engines
            .entry((i.luid, i.engine.unwrap_or(0), kind))
            .or_default() += value;
        if let Some(pid) = i.pid {
            let slot = loads
                .entry(i.luid)
                .or_default()
                .processes
                .entry(pid)
                .or_default();
            *slot = slot.max((value as f32).min(100.0));
        }
    }
    for ((luid, _, kind), sum) in engines {
        let sum = (sum as f32).min(100.0);
        let load = loads.entry(luid).or_default();
        load.total = load.total.max(sum);
        if kind.starts_with("VideoEncode") {
            load.encode = Some(load.encode.unwrap_or(0.0).max(sum));
        } else if kind.starts_with("VideoDecode") {
            load.decode = Some(load.decode.unwrap_or(0.0).max(sum));
        }
    }
    loads
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "pid_10_luid_0x00000000_0x0000D3B5_phys_0_eng_0_engtype_3D";
    const B: &str = "pid_11_luid_0x00000000_0x0000D3B5_phys_0_eng_0_engtype_3D";
    const C: &str = "pid_10_luid_0x00000000_0x0000D3B5_phys_0_eng_3_engtype_VideoDecode";

    #[test]
    fn parses_engine_and_memory_instances() {
        let e = parse_instance(A);
        assert_eq!(e.as_ref().and_then(|i| i.pid), Some(10));
        assert_eq!(e.map(|i| i.luid), Some((0, 0xD3B5)));
        let m = parse_instance("luid_0x00000000_0x0000D3B5_phys_0");
        assert_eq!(m.and_then(|i| i.pid), None);
        assert_eq!(parse_instance("garbage"), None);
        assert_eq!(parse_instance("luid_zz"), None);
    }

    #[test]
    fn sums_per_engine_and_takes_the_maximum() {
        let loads = aggregate([(A, 30.0), (B, 45.0), (C, 20.0)]);
        let load = &loads[&(0, 0xD3B5)];
        assert_eq!(load.total, 75.0);
        assert_eq!(load.decode, Some(20.0));
        assert_eq!(load.encode, None);
        assert_eq!(load.processes[&10], 30.0);
    }

    #[test]
    fn clamps_and_ignores_non_finite() {
        let loads = aggregate([(A, 90.0), (B, 90.0), (C, f64::NAN)]);
        assert_eq!(loads[&(0, 0xD3B5)].total, 100.0);
    }
}
