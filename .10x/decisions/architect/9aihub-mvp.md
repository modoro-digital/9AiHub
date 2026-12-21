# Architect — 9aihub-mvp
See ADR-001..005. Crates and contracts:

| Crate | Owns | Public contract |
|---|---|---|
| hub-ir | Canonical types | ChatRequest, Message, ContentPart, Tool, ChatResponse, Usage, StreamEvent, StopReason, WireFormat |
| hub-translate | Wire ⇄ IR, SSE parse/encode | decode_request / encode_request / decode_response / encode_response / StreamDecoder / StreamEncoder / SseParser / encode_error |
| hub-squeeze | Tool-result compression | squeeze_request(&mut ChatRequest, &SqueezeConfig) -> SqueezeStats |
| hub-registry | Provider TOML catalog | Registry::builtin / with_overrides, Provider, ModelInfo, cost() |
| hub-router | Model resolution, profiles, health, budgets, error classes | Router::plan / report / record_spend / health_snapshot, classify() |
| hub-store | Config file, SQLite logs, secrets | Config, Store, SecretStore |
| hub-connect | Client tool config writers | detect / connect / disconnect per client |
| hub-server | axum proxy + admin API + upstream HTTP | start(ServerOptions) -> ServerHandle |
| 9aihub (crates/cli) | CLI | serve, connect, disconnect, status, doctor, key |
| apps/desktop | Tauri 2 + React UI | consumes admin API |

Request flow: ingress decode → squeeze → router.plan → for each attempt: encode → upstream → on 2xx stream through (fallback only before first byte) → ledger → events.
Failure modes: all candidates exhausted → 503 in client format with per-attempt summary; upstream mid-stream error → client error event; DB write failure → logged, never fails request.
