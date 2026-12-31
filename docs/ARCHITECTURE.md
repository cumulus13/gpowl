# Architecture

## Modules

| Path | Responsibility |
|---|---|
| `src/backend/` | Telemetry sources and merging |
| `src/sampler.rs` | Sampling thread, process names, publication |
| `src/history.rs`, `src/alerts.rs` | Bounded series, threshold alerts |
| `src/tui/` | State and keys (`app`), rendering (`ui`), terminal loop |
| `src/web/`, `web/` | HTTP server and embedded dashboard |
| `src/export.rs` | Table, CSV, Prometheus |

## Data model

```mermaid
classDiagram
  Snapshot "1" *-- "many" Gpu
  Snapshot "1" *-- "many" Alert
  Gpu "1" *-- "many" GpuProcess
  class Backend {
    <<trait>>
    name()
    sample()
  }
  Backend <|.. NvmlBackend
  Backend <|.. WddmBackend
  Backend <|.. SysfsBackend
  Backend <|.. IoRegBackend
  Backend <|.. MockBackend
```

## One sampling cycle

```mermaid
sequenceDiagram
  participant S as Sampler
  participant B as Backends
  participant A as Alerts
  participant C as Consumers
  S->>B: sample() each, panics isolated
  B-->>S: GPUs or an error (becomes a warning)
  S->>S: merge by PCI address or device id
  S->>S: resolve process names and users
  S->>A: evaluate thresholds
  S->>C: publish Arc<Snapshot>
```

## Merging

```mermaid
flowchart TD
  G[GPU from a later backend] --> M{Same PCI address, or same device id?}
  M -->|yes| F[Fill only missing values]
  M -->|no| N[Add as a new GPU]
```

Identical cards without a PCI address (Windows) are paired in enumeration order. On a system with several identical NVIDIA cards, values that only WDDM provides could be attributed to the sibling card; NVML values are never overwritten.

## Design decisions

- One thread owns vendor handles; readers only see immutable snapshots, so a slow client cannot stall sampling.
- Unknown is `Option::None` everywhere.
- Server-Sent Events instead of WebSocket: the data flows one way.
- The dashboard is plain HTML, CSS and JavaScript compiled into the binary: no Node build, no CDN, strict CSP.
- Windows utilization follows Task Manager: sum per engine, then take the busiest.
- `unsafe` is confined to `backend/windows.rs`, with a `SAFETY` note at each block.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)