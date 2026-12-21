# 9AIHub — MVP Design (DRAFT, awaiting approval)

**Date:** 2026-12-21
**Status:** Draft — Phase 0 (Brainstorming). No code until approved.
**Audience:** Global developer community. Open source. English-only product and docs.

---

## 1. Bottom line

Build a **lean, single-binary Rust router** for AI coding tools, plus a **Tauri desktop app** for live monitoring.
Learn from 9Router's mechanisms (error classification, combo fallback, tool-result compression), but do **not** port its 185K-LOC Next.js codebase.
The MVP wins on three things competitors do poorly together: **zero-config client setup, transparent routing ("why this route"), and a visible savings ledger**.

Providers ship **data-first**: each provider is a declarative file, so adding a model or provider in later commits is mostly a config PR, not Rust code.

## 2. Positioning and why this can win

The space is crowded: claude-code-router (JS), claude-code-mux, ferryllm, litellm-rs, cliproxy (Rust), LiteLLM (Python), 9Router (JS).
"Rust + fast" alone is not a moat: proxy latency is dominated by upstream LLM latency.

Our differentiation, in priority order:

1. **Setup in one command** — `9aihub connect claude-code` writes the client config (with backup and `9aihub disconnect` to revert). Most tools require hand-editing env vars.
2. **Explainable routing** — every request in the log shows which tier/account/model served it and why (e.g. "Anthropic key #1 cooling down 42s after 429 → fell back to OpenRouter/deepseek-v3").
3. **Savings ledger** — tokens saved by compression and $ saved vs. a direct baseline, per day and per tool. This is the "aha" number on the dashboard and the viral screenshot.
4. **Tiny footprint** — single static binary (~15 MB target), <30 MB RAM idle, starts in <100 ms. Desktop app via Tauri (~10 MB), not Electron.

## 3. Scope

### MVP (v0.1)
- OpenAI-compatible endpoint `POST /v1/chat/completions` and Anthropic-compatible `POST /v1/messages` (streaming + non-streaming, tools, images).
- `GET /v1/models` listing all configured routes.
- Format translation: OpenAI Chat ⇄ Anthropic Messages ⇄ Gemini (via canonical internal model).
- **Providers (official API keys, big players first):** Anthropic, OpenAI, Google Gemini, OpenRouter (unlocks 300+ models immediately), Ollama (local/free tier).
- Multi-account per provider: round-robin with health awareness.
- Tiered fallback via **Profiles** (see §5).
- **Squeeze** token saver (our tool-result compressor, see §6).
- Usage + cost tracking (SQLite), budget caps per tier.
- CLI: `9aihub serve | connect <tool> | disconnect <tool> | status | doctor`.
- Desktop app: tray icon, Live requests, Savings, Providers & accounts, Profiles, Settings.
- Clients verified: Claude Code, Codex CLI, Cursor, Cline, OpenCode.

### v0.2+ (later commits)
- Cheap tier providers: DeepSeek, Z.ai GLM, MiniMax, Moonshot Kimi, Qwen, xAI, Groq, Mistral.
- OpenAI Responses API endpoint (for newer Codex).
- CLI Bridge for subscriptions via official CLIs (see §9.1) — opt-in, experimental.
- Empty-stream failover, context-overflow auto-reroute to a larger-context model.
- Headless web dashboard (same React build served by the binary) for servers/Docker.

### Explicitly out of scope
- Web-scraping "free" providers (chatgpt-web, gemini-web, etc.) and MITM interception — legal/ToS risk and high maintenance; would damage OSS reputation.
- Image/video/TTS/STT endpoints.
- Multi-user / team server mode, auth for remote access (v0.1 binds to 127.0.0.1 only).

## 4. Architecture

```
 CLI tool ──HTTP──▶ 9aihub (127.0.0.1:31391)
                     │
   ┌─────────────────┼─────────────────────────────────────┐
   │ ingress (axum)  │ /v1/chat/completions  /v1/messages  │
   │        ▼        │                                     │
   │ decode → Canonical Request (IR)                       │
   │        ▼                                              │
   │ Squeeze (compress tool results, exempt Read tools)    │
   │        ▼                                              │
   │ Router: Profile → tiers → candidates                  │
   │   (health, cooldown, budget, capability filter)       │
   │        ▼                                              │
   │ Provider adapter (wire format from registry)          │
   │        ▼  stream back, translate to client format     │
   │ Ledger: tokens, cost, savings, route reason → SQLite  │
   └───────────────────────────────────────────────────────┘
                     │ event bus (tokio broadcast)
                     ▼
          Desktop app (Tauri 2, in-process) / CLI status
```

### Cargo workspace (each crate one purpose)

| Crate | Purpose | Depends on |
|---|---|---|
| `hub-ir` | Canonical request/response/stream-event types | — |
| `hub-translate` | OpenAI / Anthropic / Gemini ⇄ IR, incl. SSE streaming | hub-ir |
| `hub-registry` | Loads declarative provider + model files (TOML), validates schema | — |
| `hub-squeeze` | Tool-result compression filters, pure functions | hub-ir |
| `hub-router` | Profiles, tiers, account pool, health/circuit breaker, error classifier | hub-ir, hub-registry |
| `hub-store` | SQLite (usage, ledger, settings); secrets in OS keychain | — |
| `hub-server` | axum HTTP server, wires everything, emits events | all above |
| `9aihub` (bin) | CLI entrypoint | hub-server |
| `apps/desktop` | Tauri 2 + React + TypeScript + Tailwind + shadcn/ui; embeds hub-server | hub-server |

Key stack: tokio, axum, reqwest (rustls), serde, rusqlite, keyring, tracing, clap.

### Declarative provider file (example)

```toml
# providers/anthropic.toml
id = "anthropic"
name = "Anthropic"
wire = "anthropic-messages"
base_url = "https://api.anthropic.com"
auth = { kind = "header", header = "x-api-key" }
docs = "https://docs.anthropic.com"

[[models]]
id = "claude-sonnet-4-5"
context = 200000
input_per_mtok = 3.0
output_per_mtok = 15.0
caps = ["tools", "vision", "streaming"]
```

New provider with an existing wire format = one TOML file + a test fixture. Only a new wire format needs Rust.

## 5. Routing: Profiles (simpler than "combos")

A **Profile** is a named, ordered list of tiers. The client selects it via the model name, e.g. model `hub/balanced` or `hub/coding`. Passing a concrete model (`anthropic/claude-sonnet-4-5`) bypasses profiles.

Built-in profiles (editable):
- `hub/best` — strongest models first, fall back on failure only.
- `hub/balanced` (default) — Tier 1 paid/subscription → Tier 2 cheap → Tier 3 free/local.
- `hub/cheap` — cheapest capable model first.

Per-candidate selection: skip if (a) account cooling down, (b) circuit open, (c) tier budget exhausted, (d) model lacks a required capability (vision/tools/context size). Among remaining accounts in a tier: round-robin, weighted by recent latency.

**Error classification (lesson learned from 9Router):** separate *credential-at-fault* (401/403/429/quota text → cool down that account, honor `Retry-After`, exponential backoff capped at 4 min) from *request-at-fault* (400 validation, context overflow → do not cool down the account; try next candidate or return the real error). Never mask the upstream error.

Mid-stream failures: fallback only before the first token is sent to the client; after that, surface the error (no silent duplicate output).

## 6. Squeeze — tool-result compression

- Normalize: strip ANSI, collapse `\r` progress redraws, trailing whitespace.
- Command-aware filters: git diff/status/log, ls/tree/find, grep, test runners (cargo, pytest, jest, go test), build logs (dedupe repeated lines), smart head/tail truncation.
- **Never** modify results of file-read tools (`Read`, `read_file`, `view` …) — changing on-disk bytes breaks later Edit tool calls.
- Never return output longer than input. Every filter is a pure function with golden-file tests.
- Measure: tokens before/after per request → Savings ledger. Users can toggle per profile.

## 7. Desktop app (UI)

Tauri 2 tray app, dark/light, modern dev-tool aesthetic (Linear/Raycast style), keyboard-first (⌘K command palette).
Screens:
1. **Overview** — today's requests, tokens saved, $ saved, active profile, health dots per provider.
2. **Live** — streaming request log; click a row for route reason, latency, tokens, before/after Squeeze diff.
3. **Providers** — add API key (paste → validate with a test call → stored in OS keychain), accounts per provider, quota/cooldown state.
4. **Profiles** — drag-and-drop tiers, budget caps.
5. **Connect tools** — one-click setup for detected clients (Claude Code, Codex, Cursor, Cline, OpenCode).
6. **Settings** — port, autostart, Squeeze on/off, logs location.

The server runs in-process with the desktop app; the CLI binary runs the same server headless.

## 8. Data & security

- Bind to `127.0.0.1` only. Optional local API key for clients (generated on first run).
- Provider secrets in OS keychain (macOS Keychain, Windows Credential Manager, libsecret); never written to SQLite or logs.
- SQLite stores metadata only by default (no prompt/response bodies). Opt-in "debug capture" with a size cap and auto-expiry.
- No telemetry by default.

## 9. Key risks (flagged)

1. **Subscription reuse is ToS-restricted.** Anthropic's Claude Code legal page: developers may not "route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users" nor "collect, store, or intermediate Claude.ai credentials or session tokens"; an end user signing in to the *unmodified* Claude Code binary with their own subscription is allowed.
   Decision (2026-12-21, pending final approval):
   - 9AIHub **never reads, stores or proxies** subscription OAuth tokens. This also rules out "OAuth passthrough" (Claude Code → 9AIHub → Anthropic with the user's bearer token), because the token would transit our process.
   - Subscriptions are used via a **CLI Bridge** provider kind (v0.2): 9AIHub spawns the user's own installed, unmodified official CLI (`claude -p --output-format stream-json`, `codex exec`, `gemini`) which signs in through the vendor's own flow. Local, single-user only; never exposed on a network.
   - Known limitation: these CLIs are agents with their own tools and system prompt, not raw model APIs. A client's tool calls (Cursor, Cline) cannot be passed through faithfully, so CLI Bridge suits chat/plan/review requests, not full agent loops. It is labelled experimental, with a per-vendor ToS note in the UI.
   - Default Tier 1 in MVP = official API keys.
2. **Crowded market.** Mitigation: lead with setup UX + savings ledger, not "Rust is fast".
3. **Provider API drift.** Mitigation: registry-as-data, recorded fixtures per provider, nightly contract tests with real keys (maintainer secrets).
4. **Port 313913 is invalid** (max 65535). Proposed default: `31391`.
5. **Licensing.** 9Router is MIT; we do not copy code. If any snippet is adapted, keep attribution in NOTICE.

## 10. Testing strategy

- Unit: translators (golden JSON fixtures both directions), Squeeze filters (golden files), error classifier table tests.
- Integration: mock upstream server (wiremock) for streaming, 429 fallback, mid-stream failure, budget cutoff.
- E2E smoke: real Claude Code / Codex CLI against the binary with a mock upstream in CI.
- Benchmarks: added proxy latency p99 < 5 ms (excl. upstream), Squeeze throughput.

## 11. Success criteria (v0.1)

- Install → first successful Claude Code request via 9AIHub in < 2 minutes.
- Added latency p99 < 5 ms; idle RAM < 30 MB.
- Squeeze saves ≥ 20% input tokens on an agentic coding benchmark session, with zero broken Edit calls.
- 0 crashes across 10k mocked requests incl. fallback paths.
- Launch target: 1k GitHub stars in 60 days (Show HN, r/LocalLLaMA, X dev community).

## 12. Delivery plan (high level)

1. Workspace + IR + translators (OpenAI ⇄ Anthropic) + server, single provider passthrough.
2. Registry + Anthropic/OpenAI/Gemini/OpenRouter/Ollama.
3. Router: profiles, accounts, health, error classifier, budgets.
4. Squeeze + ledger.
5. CLI `connect`/`doctor`.
6. Desktop app.
7. CI, release builds (macOS arm64/x64, Linux, Windows), Homebrew + cargo install + GitHub Releases.

## 13. Open questions

1. Approve "API keys first; subscriptions only via CLI Bridge, never via tokens" (§9.1)?
2. Desktop app in MVP, or ship CLI + headless first and desktop in v0.2? (Recommendation: both in MVP, desktop is the differentiator.)
3. Default port `31391` OK?
4. License: MIT (recommended for adoption) or Apache-2.0?
