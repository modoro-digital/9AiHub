# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor versions may break
configuration.

## [Unreleased]

### Added
- **CLI Bridge (experimental, opt-in, ADR-009).** New provider kind `cli-bridge` with built-ins
  `claude-cli`, `codex-cli` and `gemini-cli`, all disabled until enabled. The hub runs your
  installed official CLI (`claude -p`, `codex exec`, `gemini`) headless as a subprocess, in an
  empty temp dir with the CLI's own tools off or restricted, writes one prompt to stdin and parses
  its JSON event stream into normal responses (streaming and non-streaming). 9AIHub never reads,
  copies, stores, refreshes or proxies vendor credentials; a canary/atime test enforces this.
  Auth failures map to `credential` with a "run `claude login` in a terminal" hint, usage limits to
  `rate_limit`, so routing falls back. Per-bridge concurrency cap (default 2), timeout (300 s) and
  process-group kill on timeout or client disconnect. Requests with client tools skip bridges by
  default (`[bridges.<id>].tools`). Local requests only: proxied or remote requests never reach a
  bridge. Cost is $0 and logged as `billing = "subscription"`.
- Built-in profile `hub/subscription` (bridges first, then the balanced tiers). Existing profiles
  and the default profile are unchanged.
- `9aihub bridge list|enable <id>|disable <id>|test <id>`; admin API `GET /api/bridges`,
  `PATCH /api/bridges/{id}`, `POST /api/bridges/{id}/test`; config `[bridges.<id>]` and
  `NINEAIHUB_BRIDGE_PATH`.
- Desktop: **Providers → Subscriptions (experimental)** with per-CLI detection and version, enable
  toggle, test button and a terms note; Live shows a "Subscription" badge instead of a price.
- Request log: new `billing` column (store migration v3).
- **Web dashboard + read-only sharing** (ADR-007). The hub serves the dashboard at `/`; release CLI
  binaries embed it (cargo feature `embed-ui`, `NINEAIHUB_UI_DIR` still overrides). A new
  **viewer token** (`sk-hub-view-…`, off by default) opens a read-only **Viewer API**
  (`/view/api/status|stats|usage/breakdown|topology|requests|providers|events`). It works through
  tunnels and never returns keys, base URLs, prompts, responses or upstream error text. It is
  rate-limited per token and compared in constant time.
- `9aihub share` prints a view-only link with the token in the URL fragment. `--rotate`,
  `--revoke`, `--host <name>`, and `--tunnel cloudflare|tailscale` (starts `cloudflared` and prints
  the trycloudflare link, or prints the exact `tailscale serve` command; never downloads either).
  View hosts (`view_hosts`, `NINEAIHUB_VIEW_HOSTS`) pass the Host allowlist only for `/view/*` and
  the static UI.
- Admin API: `GET/POST/DELETE /api/share`.
- Web UI: a sign-in screen (paste a link or token; the admin token works on localhost only), a view-only mode
  (Overview, Live, Usage, Provider health; every write control and Chat hidden; "View only" badge),
  a phone layout (top bar + bottom tabs, stacked KPI cards, compact live flow), and a
  **Settings → Share dashboard** card (toggle, copy, rotate, revoke, tunnel help).
- **OpenAI Responses API** (`POST /v1/responses`, ADR-006): a third client format, so Codex CLI
  works through the hub with any provider, with routing, fallback, usage logging and Squeeze
  (applied to `function_call_output` / `custom_tool_call_output`). Stateless: `store` is ignored and
  `previous_response_id`, `conversation`, `background` and `item_reference` get a 400. Supports
  messages, function calls, Codex freeform (`custom`) and `namespace` tools, `instructions`,
  `tool_choice`, `max_output_tokens`, `reasoning.effort` and streaming with the documented event
  sequence and `sequence_number`. Anthropic signed thinking round-trips through the reasoning item's
  `encrypted_content`. Hosted tools (web search, file search, ...) are dropped and named in the
  `x-9aihub-warning` header.
- **Codex CLI is now an auto client**: `9aihub connect codex` writes `[model_providers.9aihub]`
  (`wire_api = "responses"`, `experimental_bearer_token`), `model_provider` and `model` to
  `~/.codex/config.toml`; `--map model=...` sets the model; `disconnect` restores everything.
- **Connect tools v2.** Per-client model mapping: point Claude Code's Opus / Sonnet / Haiku tiers,
  subagents and startup model (`ANTHROPIC_DEFAULT_*_MODEL`, `CLAUDE_CODE_SUBAGENT_MODEL`,
  `ANTHROPIC_MODEL`), OpenCode's `model` / `small_model`, Qwen Code's model and up to three Factory
  Droid custom models at any 9AIHub profile or model. Overrides are recorded in the sidecar and
  restored on disconnect; a re-connect with fewer overrides undoes the dropped ones.
  `9aihub connect <client> --map SETTING=MODEL`.
- New clients: Qwen Code and Factory Droid (auto), Kilo Code, Roo Code, Continue, Zed, Crush, Goose
  and Aider (manual instructions with your real values). Manual clients whose config file names
  this hub are reported as connected.
- Admin API: `GET /api/clients/{id}` (model settings and current mapping),
  `POST /api/clients/{id}/connect` accepts `{model_overrides}`, `POST /api/clients/{id}/preview`.
  `ClientInfo` gains `description`, `docs_url`, `mappable`.
- Desktop: redesigned Connect screen with tool cards, filters and search, and a per-tool page with
  the model mapping editor, connection values, copyable config and a route test.
- 16 built-in providers: Z.ai GLM, MiniMax and Moonshot Kimi (Anthropic-compatible endpoints),
  Alibaba Cloud Model Studio (Qwen, international), xAI Grok, Mistral, Groq, Cerebras, Cohere
  (Compatibility API), and the open-catalog hosts Together AI, Fireworks AI, NVIDIA NIM (API
  Catalog), Nebius Token Factory, SiliconFlow, Hyperbolic and Chutes. Model lists and prices
  verified on 2026-12-21.
- CI (fmt, clippy, tests on Linux/macOS/Windows; desktop type-check, lint and build; cargo-deny)
  and a tag-triggered release workflow for CLI binaries and desktop bundles.
- Documentation: getting started, configuration, profiles and routing, Squeeze, clients, desktop,
  architecture, adding a provider.

### Fixed
- **Concurrent requests could overshoot a tier's daily budget.** Each attempt now reserves its
  estimated cost (input tokens plus an output allowance capped by `max_tokens`) before dispatch,
  the tier counts `spent + reserved` against its cap, and the reservation is settled to the actual
  cost on completion or released on failure. Overshoot is now bounded by about one request.

## [0.1.0] - Unreleased

First public release.

### Added
- **Single binary `9aihub`** serving OpenAI Chat Completions (`/v1/chat/completions`) and Anthropic
  Messages (`/v1/messages`), streaming and non-streaming, with tools and images, plus `/v1/models`
  and `/health`, on `127.0.0.1:31391`.
- **Canonical IR and translators** between OpenAI Chat, Anthropic Messages and Google Gemini,
  including SSE streaming.
- **Declarative provider registry**: Anthropic, OpenAI, Google Gemini, OpenRouter (open catalog),
  DeepSeek and Ollama (local, open catalog) as TOML files with pricing and capabilities; user
  overrides in the config directory.
- **Profiles** `hub/best`, `hub/balanced` (default) and `hub/cheap`: ordered tiers with
  capability/context filtering, round-robin across multiple accounts, per-tier daily budgets, and
  `model_map` globs.
- **Explainable routing**: every request records why it was routed where it was.
- **Two-class error handling**: credential, rate-limit and transient errors cool down the key
  (honoring `Retry-After`, exponential backoff); request errors never do and are returned verbatim.
  Fallback only happens before the first streamed byte.
- **Squeeze** tool-result compression (test output, build logs, git diff/status/log, listings, grep,
  dedupe, truncate). File-read tools and short errors are never modified; 82.6% character reduction
  across 10 recorded fixtures.
- **Ledger**: per-request tokens, cost, Squeeze savings and route reason in SQLite (metadata only).
- **Secrets** in the OS keychain with a `0600` file fallback (`NINEAIHUB_SECRETS=file`);
  `NINEAIHUB_HOME` for a single portable directory.
- **CLI**: `serve`, `connect`, `disconnect`, `clients`, `status`, `key`, `add-key`, `providers`, `doctor`.
- **Client setup**: automatic for Claude Code and OpenCode (with backup and exact revert); guided
  manual setup for Cline, Cursor and Codex CLI.
- **Desktop app** (Tauri 2): tray, overview, live requests, providers, profiles, connect, settings,
  command palette.

[Unreleased]: https://github.com/modoro-digital/9AiHub/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/modoro-digital/9AiHub/releases/tag/v0.1.0
