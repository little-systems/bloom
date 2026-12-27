# Bloom native workspace

Home for Rust-only Bloom subsystems that must be reused by the future all-Rust shell. Crates here
have **no Tauri dependency**; Tauri is one embedding host among others.

| Crate | Purpose |
| --- | --- |
| [`crates/bloom-widgets`](crates/bloom-widgets/README.md) | Native desktop widgets: flat Bloom-styled layout/runtime, mpsc API, DirectComposition/Direct2D desktop-layer host, slot grid with 12-DIP no-overlap gap, square/tile morph, desktop edit-mode library, Clock + Calendar + Battery |

## Commands

From `native/`:

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --release -p bloom-widgets -- --duration 10
cargo run --release -p bloom-widgets -- --gallery --duration 10
```

The binary is `bloom-widgets-demo`, built from the `bloom-widgets` package. The crate itself is a
library and is consumed by `src-tauri` through a thin path dependency.
