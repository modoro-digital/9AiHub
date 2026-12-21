# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor versions may break
configuration.

## [Unreleased]

### Added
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
