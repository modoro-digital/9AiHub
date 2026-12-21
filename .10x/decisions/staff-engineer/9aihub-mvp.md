# Staff Engineer — 9aihub-mvp
- Rust edition 2021, MSRV = stable 1.85+. `#![forbid(unsafe_code)]` in all crates.
- Errors: `thiserror` in libs, `anyhow` only in bin/server glue. No `unwrap()` outside tests.
- Logging: `tracing`; never log secrets or prompt bodies (redact headers authorization/x-api-key).
- Shared deps pinned in root `[workspace.dependencies]`.
- Tests: golden fixtures under `crates/<crate>/tests/fixtures`. `cargo clippy -D warnings`, `cargo fmt --check` in CI.
- Pure crates (ir, translate, squeeze, registry, router) must not do I/O (router uses injected clock: `now: Instant` params).
- Naming: product "9AIHub", binary `9aihub`, crates `hub-*`, env prefix `NINEAIHUB_`.
