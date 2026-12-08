# Development

← [Back to README](../README.md)

Requirements: Rust (stable, edition 2024, 1.85+), Node.js 24.

```sh
cd web && npm ci && npm run build && cd ..   # build the web UI (embedded into the binary)
cargo run                                   # server on :8080, data in ./data
# frontend with hot reload (proxies to :8080):
cd web && npm run dev
```

`scripts/run-local.sh [--reset]` builds both and starts on 127.0.0.1:8090.

Tests and lints: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `cd web && npm run lint && npm run typecheck && npm test`.

More developer documentation:

- [Decisions](decisions.md): design decisions with context and alternatives
- [Format verification](format-verification.md)
- [Theming](theming.md) (token reference)

The Windows build and the memory measurement are described in [Installation](installation.md).
