# gpowl

**htop for GPUs.** A fast terminal UI and a self-contained web dashboard, written in Rust. Windows first; Linux and macOS too.

Until the first crates.io release, install from a clone with `cargo install --path . --locked`.

<p align="center">
  <a href="https://raw.githubusercontent.com/licface15/images/refs/heads/main/gpowl/demo.png" target="_blank">
    <img src="https://raw.githubusercontent.com/licface15/images/refs/heads/main/gpowl/demo.png" width="100%" alt="Screenshot">
  </a>
</p>

```text
cargo install gpowl --locked
gpowl                      # terminal UI
gpowl serve --open         # web dashboard on http://127.0.0.1:9835
gpowl --demo               # try it without a GPU
```

## Features

- Live utilization, memory, temperature, power, fan, clocks, PCIe and throttle reasons, where the platform exposes them.
- Per-process GPU usage and memory, with filter, sort and confirmed process termination in the terminal.
- Dark and light themes (the web dashboard can also follow the system).
- JSON, CSV, Server-Sent Events and Prometheus output.
- Sustained-threshold alerts for temperature and memory.
- One binary, no runtime dependencies, no telemetry. The dashboard works offline.
- Secure defaults: loopback only, mandatory token for network exposure.

## Platform support

| Platform | Source | Utilization | Memory | Temp | Power / fan | Processes |
|---|---|---|---|---|---|---|
| Windows, NVIDIA | NVML + WDDM | yes | yes | yes | yes | yes |
| Windows, AMD / Intel | DXGI, PDH, D3DKMT | yes | yes | driver dependent | fan RPM if reported; no power | yes |
| Linux, NVIDIA | NVML | yes | yes | yes | yes | yes |
| Linux, AMD | sysfs + fdinfo | yes | yes | yes | yes | yes |
| Linux, Intel / other DRM | sysfs + fdinfo | from fdinfo | limited | if hwmon | if hwmon | yes |
| macOS | I/O Registry | yes | used, unified total | rarely | no | no |

A metric that cannot be read is shown as `-`, never as zero.

> **Verification status (0.1.0):** automated tests cover parsing, merging, the TUI, CLI and HTTP API. Windows and macOS code is type-checked and linted, but **no real GPU hardware has been tested yet**. Please compare with vendor tools and report differences.

## Architecture

```mermaid
flowchart LR
  subgraph Backends
    NVML[NVML]
    WDDM[Windows DXGI / PDH / D3DKMT]
    SYS[Linux sysfs / fdinfo]
    IOR[macOS ioreg]
  end
  NVML & WDDM & SYS & IOR --> COL[Collector: merge, names, alerts]
  COL --> SAM[Sampler thread]
  SAM -->|watch channel| TUI[Terminal UI]
  SAM -->|watch channel| WEB[axum server]
  WEB --> UI[Browser dashboard]
  WEB --> PROM[Prometheus]
  COL --> CLI[snapshot / stream]
```

## Documentation

[Installation](docs/INSTALL.md) · [Usage](docs/USAGE.md) · [Configuration](docs/CONFIGURATION.md) · [HTTP API](docs/API.md) · [Architecture](docs/ARCHITECTURE.md) · [Troubleshooting](docs/TROUBLESHOOTING.md) · [Development](docs/DEVELOPMENT.md) · [Releasing](docs/RELEASING.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)

## License

MIT or Apache-2.0, at your option.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)