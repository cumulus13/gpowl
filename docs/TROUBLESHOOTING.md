# Troubleshooting

Start with `gpowl doctor`.

```mermaid
flowchart TD
  A[No GPU or missing data] --> B{NVIDIA?}
  B -->|yes| C{nvidia-smi works?}
  C -->|no| D[Install or repair the driver]
  C -->|yes| E[Report an issue with doctor output]
  B -->|no| F{OS}
  F -->|Windows| G[Visible in Task Manager, Performance? Update the driver]
  F -->|Linux| H[Check /sys/class/drm and video/render groups]
  F -->|macOS| I[Run ioreg -r -c IOAccelerator]
```

| Symptom | Explanation |
|---|---|
| `NVML: ... libloading error` on a non-NVIDIA PC | Expected; it is only shown when no GPU is found, and in `doctor`. |
| No temperature on Windows AMD/Intel | The driver does not report it through WDDM. |
| Power is `-` on Windows AMD/Intel | Not available without vendor SDKs. |
| Some processes or users missing on Linux | `/proc` access is limited to your own processes without elevated rights. |
| `PdhAddEnglishCounter` warning | GPU performance counters are unavailable (old Windows, VM, or corrupt counters; try `lodctr /R` as administrator). |
| Remote desktop or VM shows nothing | The virtual display adapter exposes no GPU telemetry. |
| Odd symbols in the terminal | Use Windows Terminal or another UTF-8 terminal with true color. |

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)