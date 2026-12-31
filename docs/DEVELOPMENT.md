# Development

Requires Rust 1.95 or newer.

    cargo test --all-features
    cargo clippy --all-targets --all-features -- -D warnings
    cargo fmt --all --check
    cargo run -- --demo serve

Web files are embedded at compile time, so rebuild after editing `web/`.

## Adding a backend

1. Implement `Backend` in `src/backend/`, keeping parsing separate from FFI so it can be tested on any OS.
2. Report unreadable metrics as `None`; return `Err` only if nothing can be read.
3. Set `pci_bus_id` or `pci_device_id` so duplicates merge.
4. Register it in `detect()` and add fixture tests.

```mermaid
flowchart LR
  A[Parser + fixtures] --> B[Backend impl] --> C[detect] --> D[Update support table]
```

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)