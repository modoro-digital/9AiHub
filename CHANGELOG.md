# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor versions may break
configuration.

## [Unreleased]

### Added

- **Model radar**: a daily GitHub Actions job (`.github/workflows/model-radar.yml`, 02:00 UTC and on
  demand) compares `providers/*.toml` with the public [models.dev](https://models.dev) catalog (MIT)
  and opens or updates one pull request from `bot/model-radar` with proposed price, context-window
  and new-model edits and a summary linking each change to its source. A person reviews and merges;
  nothing is merged automatically. Price moves over 5×, to or from 0, are listed as "needs check"
  and not applied; differences under 1% (prices) or 5% (limits) are ignored as rounding; at most
  40 edits per run; models missing upstream are reported, never deleted;
  `# model-radar: pinned` opts a file or model out. New `model-radar` bin in `hub-registry`
  (no network, reads a downloaded file). See [docs/model-radar.md](docs/model-radar.md) and
  [ADR-020](.10x/adrs/020-model-radar.md).

## [0.3.0] - 2026-12-24

The team and free-tier release. Highlights:

- **118 providers** (was 22), official free tiers as first-class data and a **`hub/free`** profile.
- **Accounts, hub keys with limits, an audit log and your own domain** (Cloudflare Tunnel), and
  **server mode** for one company hub on a VPS, with a Docker image on `ghcr.io` and a compose file
  with automatic HTTPS.
- **Routing that keeps agents working:** session stickiness for prompt caches, tool-call recovery,
  empty-reply failover, **quota tracking** and user-named **combo models**.
- **Runaway Guard** stops looping or overspending agent sessions; **Secret Shield** masks keys and
  tokens before a request leaves your machine and restores them in the answer.
- **Prove** (stage 1): replay your own commits on several models, graded by your own tests.
- **Claude Opus 5.6 and Sonnet 5.6**: routable by name, first in `hub/best` (strong tier) and
  `hub/balanced`, and safe with their append-only history check (Squeeze, Secret Shield and
  tool-call recovery never change earlier turns).
- **Decision router** (experimental, off by default): a small local or hosted model (Jev, Ollaya, any chat model) sends easy turns to cheap models and hard ones to strong models.
- **Signed model & price catalog** (switched on once the maintainers publish its signing key),
  **CLI Bridge** (experimental, opt-in) and a **Homebrew** tap for the CLI.

Upgrading from 0.2.0: the database moves from schema v2 to v6 automatically on first start (back
up `9aihub.db` first if you want to be able to go back; 0.2.0 cannot open a v6 database).
`config.toml` from 0.2.0 keeps working.

### Added
- **Claude Opus 5.6 and Claude Sonnet 5.6** (ADR-018): `claude-opus-5-6` and `claude-sonnet-5-6`
  on Anthropic (1M context, 128K output, $4/$20 and $2/$10 per 1M tokens, cache reads $0.20 /
  $0.10) and `anthropic/claude-opus-5.6` / `anthropic/claude-sonnet-5.6` on OpenRouter. Before,
  these ids fell through to `hub/balanced`. `hub/best` tries Opus 5.6 before Opus 5.5 in its
  `strong` tier; `hub/balanced` and `hub/subscription` try Sonnet 5.6 before Sonnet 5.5. The 5.5
  models stay. New optional model field `history_immutable` in provider files (set on the 5.6, 5.5
  and Fable 5.2 Claude models): those models reject a conversation whose earlier turns changed, so
  the hub never rewrites their answers (no tool-call recovery for them). A wiremock test replays a
  three-turn agent conversation with Squeeze and Secret Shield on and checks that every earlier
  turn, thinking blocks and signatures included, reaches the model unchanged.
  `scripts/smoke-claude-5-6.sh` checks the same with your own key.
- **Decision router** (experimental, off by default; ADR-017,
  [docs/decision-router.md](docs/decision-router.md)): a new combo strategy `decision` with
  `class = "easy" | "hard"` per target. Before planning, the hub asks a small decision model about
  the session's first turn and puts the chosen class first; a timeout (`timeout_ms`, default
  600 ms), an error, a missing key or an `easy` verdict below `min_confidence` (default 0.7) keeps
  the hard targets first. Adapters: TypeSafe's System One wire format (`POST /v1/systemone`, one
  `choice` question) for hosted Jev, Jev through OpenRouter and the local Ollaya server, plus an
  OpenAI-chat fallback that asks any chat model (Ollama by default) for a JSON verdict. Only a
  bounded excerpt of the latest user message plus counts is sent; hosted deciders get it masked by
  the Secret Shield detector, and requests with `x-9aihub-shield: off` are never sent to them. The
  decision is reused for the rest of the session and respects sticky pins. Each call is its own
  ledger row (`client_format = "decision"`) with tokens and cost; route reasons start with
  `decision: easy|hard (confidence …)`. `[decision]` config, key in the secret store,
  owner-only `/api/decision`, `/api/decision/key`, `/api/decision/test`, a Settings card with a
  test button, a class picker on the Combos page, and `9aihub combo add … target@easy --strategy
  decision`. All tests run against mock servers.
- **Prove, stage 1** (ADR-016, [docs/prove.md](docs/prove.md)): replay your own commits on several
  models and grade them with the commit's tests. `9aihub prove scan [--repo] [--limit] [--since]
  [--max-tasks] [--test-cmd] [--json]` picks commits that change source and tests together (size
  limits, describable message, no merges, lockfile/vendored/generated paths ignored, secret-looking
  diffs skipped), detects the test command (Cargo scoped to the changed crates, pnpm/yarn/npm,
  pytest, Go, make) and runs the oracle check in a throwaway `git archive` export: tests fail twice
  on the parent with the commit's tests applied and pass twice on the commit. Spends nothing and
  sends nothing. Tasks are stored in the new schema v6 tables (`prove_tasks`, `prove_runs`,
  `prove_attempts`; metadata only, prompts are re-read from git). Isolation layer with a `Sandbox`
  trait and three backends: `docker` (`--network none`, no capabilities, pids/memory limits),
  `bwrap` (Linux namespaces, home dirs hidden, no network) and `local` (scrubbed environment only;
  `run` needs `--unsafe-local` for it); time and output limits, process-group kill, cleanup on every
  path. `prove run --models … --tasks N --budget-usd X --dry-run` prints the plan and a catalog-price
  estimate; a real run is refused unless `[prove] allow_paid = true`, a budget and `--yes` are all
  given. The runner uses the built-in harness `9aihub-mini/1` on the host (tools in the sandbox, so
  the hub stays on 127.0.0.1), one temporary budget-capped hub key per run (revoked at the end),
  a ledger check that the pinned model served every call, one retry for infra errors, and grading
  in a fresh export. `prove report [--json]`: pass rate with a 95% Wilson interval, cost per
  attempt and per pass, median time, excluded attempts, "directional only" below 10 tasks.
  Tested end to end against a mock upstream; no real provider is called by the test suite.
- **Homebrew tap** (macOS arm64/x64, Linux x86_64/aarch64): `brew install
  modoro-digital/tap/9aihub` installs the prebuilt CLI (dashboard embedded) from the release, with
  SHA-256 checks, a `brew services` service running `9aihub serve`, and caveats with the dashboard
  URL. The formula is `nineaihub` (Homebrew class names cannot start with a digit) with a `9aihub`
  alias. Template `packaging/homebrew/nineaihub.rb.in`, renderer
  `scripts/update-homebrew-formula.sh`, initial tap content in `packaging/homebrew/tap/`, and a
  `Homebrew` workflow that checks the formula on PRs (style, audit, install, test on macOS and
  Linux) and pushes it to `modoro-digital/homebrew-tap` when a release is published (needs the
  `HOMEBREW_TAP_TOKEN` secret; skipped with a notice otherwise). No cask for the desktop app yet:
  it is not signed or notarized, and Homebrew does not accept casks that fail Gatekeeper.
- **Runaway Guard** (ADR-015, [docs/runaway-guard.md](docs/runaway-guard.md)). Per agent session
  (the ADR-014 session key; hashes only, in memory, O(1) per request) the hub detects repeated
  identical turns (tool name + arguments + result, or the same reply; default 6), more than
  `max_rpm` requests a minute (120), and session caps of tokens (50 M) and USD ($20). The first
  trigger warns (`guard: warn — …` in the route reason, `x-9aihub-guard: warn`, a `guard` dashboard
  event); after `block_after` (3) triggered requests the session is blocked for `cooldown_secs`
  (600) with an error in the client's own format (`runaway_guard_error`), `x-should-retry: false`
  and `Retry-After`; 429 for Anthropic/OpenAI Chat/Gemini clients, 400 for the Responses API so
  Codex stops instead of retrying (`block_status`). Blocked requests never reach a provider.
  Resume with the dashboard Guard panel (Overview, Live), `9aihub guard list|resume <id>` or
  `POST /api/guard/{id}/resume` (audited); blocks expire. Hub keys gain `session_tokens` /
  `session_usd` overrides (schema v5; dashboard key form, `9aihub key create --session-tokens
  --session-usd`). `GET /api/guard`. `[guard]` config.
- **Secret Shield** (ADR-015, [docs/secret-shield.md](docs/secret-shield.md)). Before any request
  goes upstream (after Squeeze, every client and upstream format), API keys and tokens in the system
  prompt, messages, tool results and earlier tool-call arguments are replaced with stable
  placeholders like `[REDACTED:openai_key:3f2a]` (HMAC under a hub-only key): OpenAI, Anthropic,
  generic `sk-`, 9AIHub, Google, AWS key id + secret, GitHub, Slack, Stripe, private key blocks,
  JWTs, high-entropy `.env` secrets, and every provider key stored in the hub by exact match.
  `mask_restore` (default) puts the real values back into the answer's text and tool-call
  arguments, streams included (placeholders split across chunks, ≤ 64 bytes held). The map lives
  only for the request. Route notes `shield: masked N secrets (types)` / `shield: restored N`,
  header `x-9aihub-shield: masked=N`, counts by type in the dashboard. `[shield] mode = "off" |
  "mask" | "mask_restore"`, `allowlist`, `mandatory_for_hub_keys` (hub-key requests cannot opt out
  with `x-9aihub-shield: off`).
- **Routing reliability** (ADR-014).
  - *Session stickiness:* follow-up turns prefer the account + model that served the previous turn
    while it is healthy and allowed, so provider prompt caches keep hitting. Session key from
    `x-claude-code-session-id` (+ agent id), Codex `session-id`/`session_id`, body
    `prompt_cache_key`, `x-session-id`/`x-session-affinity`, or a hash of the system prompt and first
    user message; scoped per hub key and requested model; SHA-256 only, in memory, sliding 1 h TTL
    (`[router.sticky]`). Broken on cooldown, quota, budget, allowlist or capability; route reasons
    start with `sticky:` or say the pin was dropped.
  - *Tool-call recovery:* text tool calls (Hermes/Qwen `<tool_call>`, Mistral `[TOOL_CALLS]`, Llama
    `<|python_tag|>`, fenced or bare JSON) become real tool calls in every client format when they
    name a declared tool and the arguments fit its schema; streaming holds only text that still
    looks like a call (≤ 64 KiB). `[router] recover_tool_calls` (default on); route note
    `recovered N tool call(s) from text`.
  - *Empty-reply failover:* a 200 with no text, tool call or reasoning (non-streaming, JSON answers
    to `stream: true`, and streams before the first byte) cools that key + model down briefly and
    tries the next candidate; the last candidate's empty answer is returned. `[router]
    empty_reply_failover` (default on). Removed from the roadmap.
  - *Server mode:* `hub/free` skips NVIDIA API Catalog and Cohere trial keys (their trial terms do
    not cover a shared production hub); `[server] free_include_trial_providers = true` or
    `NINEAIHUB_FREE_INCLUDE_TRIAL=1` opts back in. `/api/providers` carries
    `free_profile_excluded`, shown on the Providers → Free tiers cards.
- **Free, signed, self-updating model & price catalog** (ADR-013, [docs/catalog.md](docs/catalog.md)).
  `.github/workflows/catalog.yml` builds `catalog.json` from `providers/*.toml` on every push to
  `main` that changes them, signs it with Ed25519 (`CATALOG_SIGNING_KEY` secret) and publishes it on
  the `catalog` branch. Hubs (desktop, `9aihub serve`, server mode) check it once a day with
  `If-None-Match`/`If-Modified-Since`, verify the signature before parsing, reject rollbacks, other
  schema versions and files over 4 MiB, accept HTTPS only, and overlay models, prices, context,
  free tiers and new HTTPS providers on the built-ins. Connection fields of existing providers and
  CLI Bridge providers are never changed; user provider files win. The last good catalog is cached
  in `<data dir>/catalog/` and re-verified on start. `[catalog] auto_update` (default `true`),
  `url`, `public_key`; `NINEAIHUB_CATALOG_AUTO_UPDATE`. New `GET/PUT /api/catalog`,
  `POST /api/catalog/refresh`, `9aihub catalog status|update`, a **Model catalog** card in
  Settings, and `catalog-tool keygen|build|sign|verify` for maintainers. Remote updates stay off
  until the official public key is set in `CATALOG_PUBLIC_KEY`.
- **Quota tracking** (ADR-011). A Quota page shows % used and time to reset per provider account and
  per hub key, with warning (≥ 80 %) and exhausted badges on provider cards and the health page.
  Sources: rate-limit headers read passively from normal responses (OpenAI/Groq-style
  `x-ratelimit-*`, Anthropic `anthropic-ratelimit-*`, OpenRouter `X-RateLimit-*` on `429`);
  opt-in, cached OpenRouter `/api/v1/key` and DeepSeek `/user/balance`; and manual daily/monthly
  request, token and USD limits in `[quota]` with reset hour, day and IANA timezone, counted from
  the request log. The router parks an exhausted account until it resets and moves accounts at
  ≥ 90 % to the back of the rotation. New endpoints `/api/quota`, `/api/quota/config`,
  `/api/quota/refresh`, `/api/me/quota` and `/view/api/quota`; the `health` event carries
  `quota_used_pct`, `quota_reset_ms`, `quota_source` and the state `exhausted`.
- **Combo models** (ADR-012). User-named models such as `my-coder` that map to an ordered list of
  `provider/model` targets with a `fallback`, weighted `round-robin` or `cheapest-first` strategy.
  Stored in `[[router.combos]]`, callable on every `/v1` endpoint, listed in `/v1/models` and model
  pickers, and filtered by hub-key model allowlists. Combos page with drag-to-reorder and a test
  button; `/api/combos` CRUD and `/api/combos/{name}/test`; `9aihub combo add|list|rm|test`.
- `[free_tier] requests_per_day` / `tokens_per_day` in provider files, used as suggested manual
  limits (OpenRouter: 50 free-model requests a day).
- **Server mode for company hubs on a VPS** (ADR-010, [docs/server-mode.md](docs/server-mode.md)).
  - `9aihub serve --server --public-url https://hub.example.com`, `[server]` in `config.toml`, or
    `NINEAIHUB_SERVER=1` + `NINEAIHUB_PUBLIC_URL` (containers). Every request is public: the dashboard
    needs the owner's sign-in (+ 2FA), `/v1` takes hub keys, the static admin token is refused even from
    loopback, the owner's proxy key stays off unless enabled, and the CLI Bridge, Cloudflare tunnels,
    view-only links and *Connect tools* are off. The public URL's host passes the Host allowlist and
    session cookies are always `__Host-…; Secure`.
  - **Trusted proxies** (`--trusted-proxy`, `NINEAIHUB_TRUSTED_PROXIES`, IPs or CIDRs; loopback always):
    the client IP for the audit log and sign-in throttling comes from `X-Forwarded-For` only through them.
  - **Encrypted secrets at rest.** With `NINEAIHUB_SECRETS_KEY` or `NINEAIHUB_SECRETS_KEY_FILE` (32 bytes,
    hex or base64), `secrets.json` is encrypted with XChaCha20-Poly1305 per entry; a plaintext file is
    migrated on start. A wrong or missing key is refused without touching the file. Required in server mode.
  - **Packaging:** multi-stage `Dockerfile` (dashboard embedded, non-root, `/data` volume,
    `9aihub healthcheck`), `deploy/docker-compose.yml` with Caddy for automatic HTTPS,
    `deploy/9aihub.service` (systemd, sandboxed), and a release job that pushes a multi-arch
    (amd64/arm64) image to `ghcr.io/modoro-digital/9aihub`.
  - First-run bootstrap from the shell only (`docker compose exec 9aihub 9aihub user add admin --owner`);
    there is no web setup page.
  - The dashboard shows a **Server** badge and hides CLI Bridge, public-access, sharing and *Connect tools*.
  - `9aihub healthcheck`; `9aihub serve` reads `NINEAIHUB_HOST` and `NINEAIHUB_PORT`.
- **118 API and local providers** (78 new). All are official API-key or local-server endpoints that speak the
  OpenAI, Anthropic or Gemini wire formats; no web scraping, MITM or subscription-token reuse.
  - **Local servers (18):** Docker Model Runner, SGLang, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI,
    GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, TGI, LocalAI,
    RamaLama, llama-swap and MLX LM, all open catalog with no listed models.
  - **Clouds and gateways:** Abacus.AI RouteLLM, AI/ML API, Alibaba Cloud Bailian (Qwen, China),
    Amazon Bedrock (OpenAI-compatible), Amazon Nova Developer API, Arcee AI, Azure OpenAI (v1 API),
    Baidu Qianfan (ERNIE), Berget AI, BytePlus ModelArk, CloudFerro Sherlock, Cloudflare Workers AI,
    Cortecs, Crusoe Managed Inference, DigitalOcean Gradient AI, Doubleword, evroc Think, FriendliAI
    Model APIs, GMI Cloud, Hetzner AI Inference, Huawei Cloud ModelArts MaaS, Infomaniak AI Tools,
    Kilo AI Gateway, LLM Gateway, LongCat (Meituan), Meta Model API, MiniMax (China), ModelScope
    API-Inference, Moonshot AI (Kimi, China), Morph, NEAR AI Cloud, Ollama Cloud, OpenCode Console,
    Oracle OCI Generative AI, Parasail, Phala Confidential AI, Poe API, poolside, Prime Intellect Inference,
    Qiniu AI Token API, Reflection AI, Regolo.ai, Sakana AI, Sarvam AI Token Factory, SenseNova
    (SenseTime), SiliconFlow (China), Snowflake Cortex, STACKIT AI Model Serving, Synthetic, Tencent
    Cloud TokenHub (Hunyuan), Tenstorrent Cloud, Thinking Machines Tinker, Tinfoil, Venice.ai, Volcano
    Engine Ark (China), Vultr Serverless Inference, W&B Inference (CoreWeave), WRITER (Palmyra),
    Xiaomi MiMo, Zhipu BigModel (GLM, China).
  - Prices marked "catalog prices" in the README come from the models.dev catalog, not the provider's
    own price page; providers with no published price are costed at $0. Prices billed in CNY are
    converted (noted per file); some EU prices may be EUR shown as-is.
  - Endpoints with an account or resource id in the URL (Azure OpenAI, Cloudflare Workers AI,
    Snowflake Cortex, Infomaniak) ship a `YOUR-…` placeholder to replace with `add-key --base-url`.
- **Remote access on your own domain** (ADR-008, [docs/remote-access.md](docs/remote-access.md)).
  - **Setup.** *Settings › Public access* (or `9aihub public setup`) takes a Cloudflare API token
    (Tunnel:Edit + DNS:Edit + Zone:Read on one zone), lists your zones, and creates a named tunnel and a
    proxied CNAME for the subdomain you choose. The hub then runs your installed `cloudflared` with the
    tunnel token in `TUNNEL_TOKEN`. If any step fails, the earlier steps are rolled back.
  - **Quick tunnels.** A `trycloudflare.com` quick tunnel needs no domain (`9aihub public setup --quick`,
    and `9aihub share --tunnel cloudflare`).
  - **Controls.** A **Public** badge shows while the hub is reachable. Stop takes one click, and
    `stop --teardown` deletes the tunnel and DNS record. The token can be removed. Off by default.
- **Accounts.** The owner signs in with an argon2id password and optional TOTP 2FA, and gets the full
  dashboard remotely. Basic accounts see their own keys' usage and can chat through their keys.
  - Cookie sessions: `__Host-`, `Secure; HttpOnly; SameSite=Strict`, 12 h idle / 7 d max.
  - CSRF token plus an Origin check.
  - Per-IP sign-in rate limit, and an account lockout with backoff.
  - `/auth/login|login/totp|session|logout`, `/api/users*`, `/api/me*`, and
    `9aihub user add|list|disable|enable|delete|reset-password` (owner recovery on the hub's computer).
- **Hub-issued API keys** (`sk-hub-u-…`).
  - **Limits:** daily and monthly tokens, daily and monthly USD, requests per minute, model globs and
    an expiry.
  - **Enforcement:** checked before routing, and a token reservation keeps concurrent requests from
    overshooting. Over a limit: `429`/`403` in the client's wire format (OpenAI, Anthropic, Responses),
    naming the limit and the reset time.
  - **Storage:** SHA-256 only and shown once. Revocation is immediate.
  - **Tracking:** request logs record `key_id`. `GET /api/requests?key_id=`, `GET /api/usage/keys`,
    and `/v1/models` filtered per key.
  - **API and CLI:** `/api/keys*` and `9aihub key create|list|revoke`.
- **Audit log** (`GET /api/audit`, *Audit log* page): sign-ins, failed sign-ins, key, user and
  config changes, and public access on/off, with actor and client IP (`CF-Connecting-IP` is trusted
  only from loopback). Kept for 366 days.
- Web UI:
  - Username/password sign-in with a TOTP step.
  - **Keys** page: create form with limits, a show-once dialog, usage bars, a per-key request list,
    and revoke.
  - **Users** and **Audit log** pages, and a **Public access** card.
  - Usage › *By key*.
  - **My usage** for basic accounts, and password/2FA under *My account*.
  - Chat picks one of the account's hub keys when signed in.
  - Mock mode covers all of it (`?login`, `?as=user`, `?as=owner`).
- Store schema v3: `users`, `sessions`, `api_keys`, `key_usage_hourly` (trigger-maintained rollup),
  `audit_log`, and `requests.key_id`.
- **CLI Bridge (experimental, opt-in, ADR-009).** New provider kind `cli-bridge` with built-ins
  `claude-cli`, `codex-cli` and `gemini-cli`, all disabled until enabled. The hub runs your
  installed official CLI (`claude -p`, `codex exec`, `gemini`) headless as a subprocess, in an
  empty temp dir with the CLI's own tools off or restricted, writes one prompt to stdin and parses
  its JSON event stream into normal responses (streaming and non-streaming). 9AIHub never reads,
  copies, stores, refreshes or proxies vendor credentials; a canary/atime test enforces this.
  Auth failures map to `credential` with a "run `claude login` in a terminal" hint, usage limits to
  `rate_limit`, so routing falls back. Per-bridge concurrency cap (default 2), timeout (300 s) and
  process-group kill on timeout or client disconnect. Requests with client tools skip bridges by
  default (`[bridges.<id>].tools`). Local requests only: only the owner's local proxy key, from a
  loopback peer with no forwarding headers and not on a public host name, reaches a bridge; hub
  keys (`sk-hub-u-…`) and remote users never do. Cost is $0 and logged as
  `billing = "subscription"`.
- Built-in profile `hub/subscription` (bridges first, then the balanced tiers). Existing profiles
  and the default profile are unchanged; existing configs get the profile appended once
  (`profiles_added`), like `hub/free`.
- `9aihub bridge list|enable <id>|disable <id>|test <id>`; admin API `GET /api/bridges`,
  `PATCH /api/bridges/{id}`, `POST /api/bridges/{id}/test`; config `[bridges.<id>]` and
  `NINEAIHUB_BRIDGE_PATH`.
- Desktop: **Providers → Subscriptions (experimental)** with per-CLI detection and version, enable
  toggle, test button and a terms note; Live shows a "Subscription" badge instead of a price.
- Request log: new `billing` column (store schema v4).
- **40 built-in providers** (was 22). New: DeepInfra, Novita AI, Hugging Face Inference Providers,
  Vercel AI Gateway, Requesty, Inception (Mercury), AI21 (Jamba), Upstage (Solar), Scaleway
  Generative APIs, OVHcloud AI Endpoints, Baseten Model APIs, Featherless, SambaNova Cloud, StepFun,
  and the local servers LM Studio, vLLM, llama.cpp server and Jan. Each file cites its sources.
- **Free tiers are first-class.** Provider files take an optional `[free_tier]` block
  (`available`, `notes`, `docs_url`, `models`) and `signup_url`. Marked: Gemini, Groq, Cerebras,
  OpenRouter (`z-ai/glm-5.3:free`), NVIDIA NIM, Cohere, SambaNova and Requesty (free models), plus
  Vercel AI Gateway, Scaleway and AI21 (free credit). `/api/providers` returns both fields.
- **`hub/free` profile**: only free-tier models, strongest free coding models first (Kimi K3,
  DeepSeek V4 Pro and GLM-5.3 on NVIDIA, GLM-5.3 `:free` on OpenRouter, Gemini 3.8 Flash, Qwen 3.8
  27B on Cerebras/Groq, …), then local models. Requests routed through it are costed at $0 for
  free-tier models. Configs saved by 0.1.0 get the profile appended once (`profiles_added`).
- Optional per-provider **`path`** override for endpoints that are not `{base}/v1/chat/completions`
  (used by DeepInfra's `/v1/openai/chat/completions`).
- Desktop: **Free tier** filter on the Providers page with limits, free models, sign-up and docs
  links and a `hub/free` callout; "Free tier" badge on provider cards and in the drawer; new logos.
- "Code for free" section in the README.
- README translations in 10 languages under `docs/i18n/` (简体中文, 日本語, 한국어, Español,
  Português (Brasil), Русский, Deutsch, Français, Tiếng Việt, Bahasa Indonesia), a language row, quick
  links and a FAQ section. The English README stays the source of truth.
- **`9aihub connect deepseek-harness`** (alias `dsh`; ADR-019): points
  [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) at the hub by setting
  `DEEPSEEK_BASE_URL` and `DEEPSEEK_API_KEY` in `~/.dsh/.env`, with the usual backup, sidecar and
  exact revert. Its DeepSeek route talks Anthropic Messages and keeps its own model names
  (`deepseek-flash`, `deepseek-v4-pro`); map them with `model_map`. `connect` warns when a key saved
  on dsh's Models page would win over the file. On the desktop Connect screen too.

### Changed
- **CI checks the server image.** A Docker workflow builds the image for linux/amd64 on pull requests
  that touch it, runs it like `deploy/docker-compose.yml` (read-only root, no capabilities, secrets
  key file) and checks `9aihub healthcheck`, Docker's health status, the embedded dashboard, owner
  bootstrap and a restart; `docker compose config` is validated too. The Homebrew tap update now
  waits until a published release has its files instead of failing.
- **View-only links work on this computer and the LAN only** (ADR-008). Through a tunnel, a proxy
  or the public host name, `/view/*` answers `403`; remote users sign in with an account instead.
  `9aihub share --tunnel cloudflare` now starts quick public access, and `--tunnel tailscale` no
  longer prints a viewer link.
- Requests that carry forwarding headers (or arrive on a public host name) count as public:
  - `/health` answers `401` there.
  - The owner's local proxy key gets `401` on `/v1/*` unless *Accept the owner's proxy key* is on.
  - Extra host names (`view_hosts`, `NINEAIHUB_VIEW_HOSTS`) pass the Host allowlist only while
    public access is on.

### Fixed
- **Secret Shield: a restored secret could go upstream unmasked on the next turn.** With
  `mask_restore`, a value that only a context pattern finds (a `.env` line such as
  `DB_PASSWORD=…`) was restored into the answer, and when the client sent that answer back the
  bare value no longer matched. A value detected anywhere in a request is now also masked wherever
  it appears later in the same request, so the provider gets back exactly what the model wrote.
- **Concurrent requests could overshoot a tier's daily budget.** Each attempt now reserves its
  estimated cost (input tokens plus an output allowance capped by `max_tokens`) before dispatch,
  the tier counts `spent + reserved` against its cap, and the reservation is settled to the actual
  cost on completion or released on failure. Overshoot is now bounded by about one request. This is
  separate from the per-key token reservation of hub keys: the two count different limits.

## [0.2.0] - 2026-12-22

### Added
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

[Unreleased]: https://github.com/modoro-digital/9AiHub/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/modoro-digital/9AiHub/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/modoro-digital/9AiHub/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/modoro-digital/9AiHub/releases/tag/v0.1.0
