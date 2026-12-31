# Installation

```mermaid
flowchart TD
  A{Have Rust 1.95+?} -->|yes| B[cargo install gpowl --locked]
  A -->|no| C[Download a release archive]
  C --> D[Verify SHA256SUMS]
  D --> E[Put gpowl on PATH]
  B --> F[gpowl doctor]
  E --> F
```

## From crates.io (after the first release)

    cargo install gpowl --locked

Without the web server: add `--no-default-features --features nvidia`.

## From source

    git clone https://github.com/cumulus13/gpowl
    cd gpowl
    cargo install --path . --locked

Windows needs the MSVC build tools ("Desktop development with C++"). Linux needs a C linker (`build-essential`).

## Release binaries

Archives are published for x86_64 and arm64 on Windows, Linux (glibc 2.35+) and macOS.

    # Windows PowerShell
    Get-FileHash .\gpowl-*.zip -Algorithm SHA256
    # Linux / macOS
    sha256sum -c SHA256SUMS --ignore-missing
    # Build provenance (GitHub CLI)
    gh attestation verify <archive> --repo cumulus13/gpowl

Binaries are not code-signed, so Windows SmartScreen or macOS Gatekeeper may warn.

## Drivers

NVIDIA metrics need the normal NVIDIA driver (it ships NVML). Other GPUs need only their standard display driver.

## Linux service

See [`packaging/gpowl.service`](../packaging/gpowl.service). Under a dynamic user, other users' processes are not visible.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)