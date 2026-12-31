# Releasing

```mermaid
flowchart LR
  A[Bump version + CHANGELOG] --> B[Tag vX.Y.Z] --> C[verify tag] --> D[CI] --> E[6 builds + provenance] --> F[GitHub release] --> G[crates.io]
```

## First release only

1. Replace every `OWNER` with your GitHub account (`Cargo.toml`, docs).
2. Check that the name is still free: <https://crates.io/crates/gpowl> (free on 2026-12-31, not reserved until published).
3. Publish manually: `cargo login`, then `cargo publish --locked`. Trusted Publishing cannot create a new crate.
4. On crates.io, add a Trusted Publisher: your repository, workflow `release.yml`, environment `release`.
5. In GitHub, create the `release` environment and protect it with required reviewers.

Tagging `v0.1.0` after publishing by hand still creates the GitHub release with binaries; only its final `crates-io` job fails, because that version already exists. From `0.1.1` on, the whole pipeline is automatic.

## Before tagging

Test on real hardware and record the results in the changelog. Run `cargo publish --dry-run`.

## 👤 Author
        
[Hadi Cahyadi](mailto:cumulus13@gmail.com)
    

[![Buy Me a Coffee](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://www.buymeacoffee.com/cumulus13)

[![Donate via Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/cumulus13)
 
[Support me on Patreon](https://www.patreon.com/cumulus13)