# Usage

| Command | Purpose |
|---|---|
| `gpowl` / `gpowl top` | Terminal UI |
| `gpowl serve` | Web dashboard, API, metrics |
| `gpowl snapshot -f table\|json\|csv\|prometheus [-p]` | One sample |
| `gpowl stream -f json\|csv [-n COUNT]` | Continuous JSON Lines or CSV |
| `gpowl doctor` | Show detected backends and GPUs (exit code 2 if none) |
| `gpowl config path\|show\|init` | Manage configuration |
| `gpowl completions powershell\|bash\|zsh\|fish\|elvish` | Shell completions |

Global flags: `--interval <ms>`, `--theme dark|light`, `--config <file>`, `--demo`.

## Terminal keys

| Key | Action |
|---|---|
| Up, Down, PgUp, PgDn, Home, End | Select a process |
| `m` `u` `p` `n` | Sort by memory, usage, PID, name |
| `/` | Filter; Enter keeps, Esc clears |
| `k` or F9 | Terminate process (asks for `y`) |
| Tab | Scroll the GPU list |
| Space | Pause the display |
| `+` / `-` | Change the refresh interval |
| `t` | Dark or light theme |
| `?` | Help |
| `q`, Ctrl+C | Quit |

Termination sends SIGTERM on Linux and macOS and force-terminates on Windows. gpowl re-checks the process name first and refuses in demo mode. Unsaved work in the target process is lost on Windows.

## Web dashboard

    gpowl serve --open

For access from another machine, prefer an SSH tunnel:

    ssh -L 9835:127.0.0.1:9835 user@gpu-box

Or expose it with a token (plain HTTP, so only on a trusted network or behind TLS):

    # PowerShell
    $env:GPOWL_TOKEN = "a-long-random-secret"; gpowl serve --bind 0.0.0.0

The browser asks for the token and keeps it for the tab session. The web UI cannot terminate processes.

## Logging

    gpowl stream -f csv -i 5000 > gpu.csv

On Windows PowerShell 5.1, `>` writes UTF-16; use `| Out-File -Encoding utf8 gpu.csv` if your tool needs UTF-8.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)