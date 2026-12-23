# Architecture

9AIHub is a Cargo workspace of single-purpose crates plus a Tauri app. All traffic is decoded into
one **canonical intermediate representation (IR)**, processed, then encoded into the provider's wire
format. Adding a client or provider format means writing one encoder/decoder pair, not N×M translators.

Design records live in [`.10x/adrs/`](../.10x/adrs/) (ADR-001 to ADR-005) and the MVP spec in
[`.10x/specs/`](../.10x/specs/).

## Request flow

```
 client ──HTTP──▶ hub-server (axum, 127.0.0.1:31391)
                   │  /v1/chat/completions (OpenAI)   /v1/messages (Anthropic)
                   │  /v1/responses (OpenAI Responses, client-side only)
                   ▼
              hub-translate: decode → hub-ir ChatRequest
                   ▼
              hub-squeeze: compress tool results (read tools exempt)
                   ▼
              hub-router: plan() → ordered attempts (profile → tiers → targets → accounts)
                   ▼
        ┌──── for each attempt ─────────────────────────────────────────────┐
        │ hub-translate: encode for provider wire format (hub-registry)     │
        │ upstream call (reqwest + rustls), key from hub-store SecretStore  │
        │ error before first byte? classify() → router.report() → next      │
        │ success → stream back, translated to the client's format          │
        └───────────────────────────────────────────────────────────────────┘
                   ▼
              hub-store: RequestLog → SQLite (metadata only); router.record_spend()
                   ▼
              event bus → /api/events (SSE) → desktop app
```

Failure modes:
- All candidates exhausted → 503 in the client's format, with a per-attempt summary.
- Upstream fails mid-stream → error event to the client. No fallback after the first byte.
- Ledger (SQLite) write fails → logged, never fails the request.

## Crate map

| Crate | Owns | Public contract | Depends on |
|---|---|---|---|
| [`hub-ir`](../crates/hub-ir) | Canonical types | `ChatRequest`, `Message`, `ContentPart`, `Tool`, `ChatResponse`, `Usage`, `StreamEvent`, `StopReason`, `WireFormat` | — |
| [`hub-translate`](../crates/hub-translate) | Wire ⇄ IR, SSE parse/encode | `decode_request`, `encode_request`, `decode_response`, `encode_response`, `StreamDecoder`, `StreamEncoder`, `SseParser`, `encode_error` | hub-ir |
| [`hub-squeeze`](../crates/hub-squeeze) | Tool-result compression | `squeeze_request(&mut ChatRequest, &SqueezeConfig) -> SqueezeStats` | hub-ir |
| [`hub-registry`](../crates/hub-registry) | Provider TOML catalog | `Registry::builtin`, `Registry::with_overrides`, `Provider`, `ModelInfo`, `cost()` | hub-ir |
| [`hub-router`](../crates/hub-router) | Model resolution, profiles, health, budgets, error classes | `Router::plan`, `report`, `record_spend`, `health_snapshot`, `classify()` | hub-ir, hub-registry |
| [`hub-store`](../crates/hub-store) | Config file, SQLite logs and accounts, secrets | `Paths`, `Config`, `Store`, `SecretStore` | hub-router, hub-squeeze |
| [`hub-connect`](../crates/hub-connect) | Client config writers | `clients`, `connect`, `disconnect` | — |
| [`hub-server`](../crates/hub-server) | axum proxy + admin API + upstream HTTP | `start(ServerOptions) -> ServerHandle` | all of the above |
| [`hub-prove`](../crates/hub-prove) | Prove: task scan, sandboxes, harness, grading, report ([ADR-016](../.10x/adrs/016-prove.md)) | `scan::scan`, `Sandbox`, `Workspace`, `plan::build`/`gate`, `runner::execute`, `report::build` | hub-store, hub-registry, hub-ir |
| [`nineaihub`](../crates/cli) (bin `9aihub`) | CLI | `serve`, `connect`, `disconnect`, `clients`, `status`, `key`, `add-key`, `providers`, `doctor` | hub-server, hub-store, hub-connect, hub-registry |
| [`apps/desktop`](../apps/desktop) | Tauri 2 + React UI | consumes the admin API | hub-server, hub-store |

## Principles

- **Pure core.** `hub-ir`, `hub-translate`, `hub-squeeze`, `hub-registry` and the router's policy
  do no I/O. The router takes `now: Instant` as a parameter. All of it is table- and golden-tested.
- **Data-driven providers.** A provider is a TOML file ([ADR-002](../.10x/adrs/002-declarative-provider-registry.md)).
  Rust code exists per *wire format*, not per provider.
- **Two-class errors.** Credential/rate-limit/transient problems cool down a key; request problems
  never do and are returned verbatim ([ADR-003](../.10x/adrs/003-routing-profiles-and-error-classes.md)).
- **One UI, two hosts.** The desktop app uses the HTTP admin API, not Tauri IPC, so it can be served
  headless later ([ADR-004](../.10x/adrs/004-desktop-tauri-embedded-server.md)).
- **Local and private by default.** Bind `127.0.0.1`, keys in the OS keychain, metadata-only logs,
  no telemetry, never touch subscription OAuth tokens ([ADR-005](../.10x/adrs/005-secrets-and-privacy.md)).

## Code conventions

- Rust 2021, MSRV 1.85, `#![forbid(unsafe_code)]` in every crate.
- `thiserror` in libraries, `anyhow` only in the server/CLI glue. No `unwrap()` outside tests.
- `tracing` for logs. Never log secrets or prompt bodies; redact `authorization`/`x-api-key`.
- Shared dependency versions live in the root `[workspace.dependencies]`.
- Golden fixtures go under `crates/<crate>/tests/fixtures`.
