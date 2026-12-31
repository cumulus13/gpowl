# Configuration

`gpowl config path` prints the location; `gpowl config init` creates the file. Precedence, highest first:

```mermaid
flowchart LR
  A[Command line flags] --> B[Environment: GPOWL_CONFIG, GPOWL_TOKEN] --> C[Config file] --> D[Built-in defaults]
```

```toml
interval_ms = 1000       # 200 to 60000
history = 300            # samples kept per GPU, 2 to 36000
theme = "dark"           # terminal theme: dark | light

[alerts]
temperature_c = 85.0     # critical at +10 °C
memory_percent = 95.0
sustain_samples = 3      # consecutive samples before alerting

[web]
bind = "127.0.0.1"
port = 9835
# token = "long-random-secret"
```

Unknown keys are errors, so typos do not pass silently. If the file holds a token, restrict its permissions.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)