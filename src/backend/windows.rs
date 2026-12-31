//! Every Windows GPU, any vendor: DXGI for adapters, PDH "GPU Engine" counters
//! (the source Task Manager uses) for load and memory, and D3DKMT for
//! temperature. No vendor SDK and no administrator rights required.

use super::{wddm, Backend, BackendError};
use crate::model::{Gpu, GpuProcess, ProcessKind, Vendor};
use std::collections::{BTreeMap, HashMap};
use windows::core::{w, PCWSTR};
use windows::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTER_PERFDATA,
    D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO,
    KMTQAITYPE_ADAPTERPERFDATA,
};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};

struct Adapter {
    luid: LUID,
    name: String,
    vendor_id: u32,
    device_id: u32,
    dedicated: u64,
}

/// Owns a PDH query handle and its counters.
struct Query {
    handle: PDH_HQUERY,
    engine: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
    process_memory: PDH_HCOUNTER,
}

// SAFETY: PDH handles are not tied to the creating thread, and `Query` is only
// ever used through `&mut WddmBackend`, so there is no concurrent access.
unsafe impl Send for Query {}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by PdhOpenQueryW and closed once.
        unsafe { PdhCloseQuery(self.handle) };
    }
}

pub struct WddmBackend {
    query: Query,
}

fn check(status: u32, what: &str) -> Result<(), BackendError> {
    if status == 0 {
        Ok(())
    } else {
        Err(BackendError::Unavailable(format!("{what}: 0x{status:08X}")))
    }
}

impl WddmBackend {
    pub fn new() -> Result<Self, BackendError> {
        let mut handle = PDH_HQUERY::default();
        // SAFETY: `handle` is a valid out pointer.
        check(
            unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) },
            "PdhOpenQuery",
        )?;
        let mut query = Query {
            handle,
            engine: PDH_HCOUNTER::default(),
            dedicated: PDH_HCOUNTER::default(),
            shared: PDH_HCOUNTER::default(),
            process_memory: PDH_HCOUNTER::default(),
        };
        let add = |path: PCWSTR| {
            let mut counter = PDH_HCOUNTER::default();
            // SAFETY: valid query, NUL-terminated path and out pointer.
            check(
                unsafe { PdhAddEnglishCounterW(handle, path, 0, &mut counter) },
                "PdhAddEnglishCounter",
            )
            .map(|()| counter)
        };
        query.engine = add(w!(r"\GPU Engine(*)\Utilization Percentage"))?;
        query.dedicated = add(w!(r"\GPU Adapter Memory(*)\Dedicated Usage"))?;
        query.shared = add(w!(r"\GPU Adapter Memory(*)\Shared Usage"))?;
        query.process_memory = add(w!(r"\GPU Process Memory(*)\Dedicated Usage"))?;
        // Rate counters need a first collection to compare against.
        // SAFETY: valid query handle.
        unsafe { PdhCollectQueryData(handle) };
        Ok(Self { query })
    }
}

/// Reads all instances of a wildcard counter. An empty list means "no data".
fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    // The instance list can grow between the sizing call and the read.
    for _ in 0..3 {
        let (mut bytes, mut count) = (0u32, 0u32);
        // SAFETY: a null buffer with zero size asks for the required size.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None)
        };
        if status != PDH_MORE_DATA || bytes == 0 {
            return Vec::new();
        }
        // u64 storage keeps the items correctly aligned.
        let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: `items` points to at least `bytes` writable, aligned bytes.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                Some(items),
            )
        };
        if status == PDH_MORE_DATA {
            continue;
        }
        if status != 0 {
            return Vec::new();
        }
        // SAFETY: PDH initialised `count` items at the start of the buffer, and
        // their name pointers refer into the same buffer, which is still alive.
        return unsafe { std::slice::from_raw_parts(items, count as usize) }
            .iter()
            .filter(|i| {
                matches!(
                    i.FmtValue.CStatus,
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                )
            })
            .filter_map(|i| {
                // SAFETY: a valid item has a NUL-terminated name, and the
                // requested format selects the `doubleValue` union member.
                unsafe { Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue)) }
            })
            .collect();
    }
    Vec::new()
}

/// Re-enumerated on every sample so hot-plug and driver restarts are handled.
fn adapters() -> Result<Vec<Adapter>, BackendError> {
    // SAFETY: plain COM factory creation.
    let factory: IDXGIFactory1 =
        unsafe { CreateDXGIFactory1() }.map_err(|e| BackendError::Sample(format!("DXGI: {e}")))?;
    let mut list = Vec::new();
    for index in 0.. {
        // SAFETY: an out-of-range index returns an error, ending the loop.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        // SAFETY: `adapter` is a live interface.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let len = desc
            .Description
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(desc.Description.len());
        list.push(Adapter {
            luid: desc.AdapterLuid,
            name: String::from_utf16_lossy(&desc.Description[..len]),
            vendor_id: desc.VendorId,
            device_id: desc.DeviceId,
            dedicated: desc.DedicatedVideoMemory as u64,
        });
    }
    Ok(list)
}

/// Temperature, fan and memory clock from the display driver (WDDM 2.4+).
fn perf_data(luid: LUID) -> Option<D3DKMT_ADAPTER_PERFDATA> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: luid,
        hAdapter: 0,
    };
    // SAFETY: valid in/out structure.
    if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) }.0 != 0 {
        return None;
    }
    let mut data = D3DKMT_ADAPTER_PERFDATA::default();
    let mut info = D3DKMT_QUERYADAPTERINFO {
        hAdapter: open.hAdapter,
        Type: KMTQAITYPE_ADAPTERPERFDATA,
        pPrivateDriverData: std::ptr::from_mut(&mut data).cast(),
        PrivateDriverDataSize: std::mem::size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
    };
    // SAFETY: `info` describes a live buffer of the stated size.
    let status = unsafe { D3DKMTQueryAdapterInfo(&mut info) };
    let close = D3DKMT_CLOSEADAPTER {
        hAdapter: open.hAdapter,
    };
    // SAFETY: closes the handle opened above exactly once.
    let _ = unsafe { D3DKMTCloseAdapter(&close) };
    (status.0 == 0).then_some(data)
}

impl Backend for WddmBackend {
    fn name(&self) -> &'static str {
        "wddm"
    }

    fn sample(&mut self) -> Result<Vec<Gpu>, BackendError> {
        // SAFETY: valid query handle.
        let status = unsafe { PdhCollectQueryData(self.query.handle) };
        if status != 0 {
            return Err(BackendError::Sample(format!(
                "PdhCollectQueryData: 0x{status:08X}"
            )));
        }
        let engine = values(self.query.engine);
        let loads = wddm::aggregate(engine.iter().map(|(n, v)| (n.as_str(), *v)));
        let by_luid = |counter| -> HashMap<(u32, u32), u64> {
            let mut map = HashMap::new();
            for (name, value) in values(counter) {
                if let Some(i) = wddm::parse_instance(&name) {
                    *map.entry(i.luid).or_default() += value.max(0.0) as u64;
                }
            }
            map
        };
        let dedicated = by_luid(self.query.dedicated);
        let shared = by_luid(self.query.shared);
        let process_memory: Vec<(wddm::Instance, u64)> = values(self.query.process_memory)
            .into_iter()
            .filter_map(|(n, v)| Some((wddm::parse_instance(&n)?, v.max(0.0) as u64)))
            .collect();

        Ok(adapters()?
            .into_iter()
            .map(|a| {
                let key = (a.luid.HighPart as u32, a.luid.LowPart);
                let load = loads.get(&key);
                let mut processes: BTreeMap<u32, GpuProcess> = BTreeMap::new();
                let blank = |pid| GpuProcess {
                    pid,
                    kind: ProcessKind::Unknown,
                    ..GpuProcess::default()
                };
                for (i, bytes) in process_memory.iter().filter(|(i, _)| i.luid == key) {
                    if let Some(pid) = i.pid {
                        processes
                            .entry(pid)
                            .or_insert_with(|| blank(pid))
                            .memory_bytes = Some(*bytes);
                    }
                }
                for (&pid, &percent) in load.iter().flat_map(|l| &l.processes) {
                    processes
                        .entry(pid)
                        .or_insert_with(|| blank(pid))
                        .gpu_percent = Some(percent);
                }
                processes.retain(|_, p| {
                    p.memory_bytes.unwrap_or(0) > 0 || p.gpu_percent.unwrap_or(0.0) > 0.0
                });
                let perf = perf_data(a.luid);
                Gpu {
                    id: format!("luid-{:08x}-{:08x}", key.0, key.1),
                    name: a.name,
                    vendor: Vendor::from_pci(a.vendor_id),
                    backend: "wddm".into(),
                    pci_device_id: Some(a.device_id),
                    utilization: load.map(|l| l.total),
                    encoder: load.and_then(|l| l.encode),
                    decoder: load.and_then(|l| l.decode),
                    memory_used: dedicated.get(&key).copied(),
                    memory_total: (a.dedicated > 0).then_some(a.dedicated),
                    shared_memory_used: shared.get(&key).copied(),
                    // Reported in tenths of a degree; zero means unsupported.
                    temperature_c: perf
                        .filter(|p| p.Temperature > 0)
                        .map(|p| p.Temperature as f32 / 10.0),
                    fan_rpm: perf.filter(|p| p.FanRPM > 0).map(|p| p.FanRPM),
                    memory_clock_mhz: perf
                        .filter(|p| p.MemoryFrequency > 0)
                        .map(|p| (p.MemoryFrequency / 1_000_000) as u32),
                    processes: processes.into_values().collect(),
                    ..Gpu::default()
                }
            })
            .collect())
    }
}
