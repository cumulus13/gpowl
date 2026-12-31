# HTTP API

Base URL: `http://127.0.0.1:9835`. With a token configured, `/api/*` and `/metrics` need `Authorization: Bearer <token>`. Tokens in the query string are not accepted.

| Path | Content |
|---|---|
| `GET /healthz` | `ok` (no authentication) |
| `GET /api/v1/snapshot` | Latest snapshot as JSON |
| `GET /api/v1/history` | `{ gpu_id: [ {t, utilization, memory, temperature, power} ] }` |
| `GET /api/v1/stream` | Server-Sent Events; each `data:` is a snapshot |
| `GET /metrics` | Prometheus text format |

```mermaid
sequenceDiagram
  participant B as Browser
  participant S as gpowl
  participant T as Sampler
  B->>S: GET / (static assets)
  B->>S: GET /api/v1/history (Bearer)
  S-->>B: recent points
  B->>S: GET /api/v1/stream (Bearer)
  loop every interval
    T->>S: new snapshot
    S-->>B: data: {...}
  end
```

## Snapshot

Top level: `timestamp_ms`, `host`, `os`, `interval_ms`, `gpus[]`, `alerts[]`, `warnings[]`. Unknown metrics are `null`. Memory is in bytes, temperature in °C, power in watts, clocks in MHz, PCIe throughput in KB/s. See [`src/model.rs`](../src/model.rs) for every field.

Errors: `401` bad token, `403` unexpected `Host` header, `503` more than 64 live streams.

## Prometheus

```yaml
scrape_configs:
  - job_name: gpowl
    authorization: { credentials: "a-long-random-secret" }
    static_configs:
      - targets: ["gpu-box:9835"]
```

Metrics are prefixed `gpowl_gpu_` and labelled by `gpu`.


## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)