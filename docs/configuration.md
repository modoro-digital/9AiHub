# Configuration

9AIHub reads one TOML file, `config.toml`. It is created on first run with defaults, a freshly
generated proxy key and admin token, and the three built-in profiles written out in full, so the easiest way to
customize is to edit that generated file. The desktop app's Profiles and Settings pages edit the same
file through the admin API.

## File locations

| OS | Config dir (`config.toml`, `providers/`, `secrets.json`) | Data dir (`9aihub.db`) |
|---|---|---|
| Linux | `$XDG_CONFIG_HOME/9aihub` (usually `~/.config/9aihub`) | `$XDG_DATA_HOME/9aihub` (usually `~/.local/share/9aihub`) |
| macOS | `~/Library/Application Support/9aihub` | same |
| Windows | `%APPDATA%\9aihub` | same |

Directories are created with mode `0700` on Unix; `config.toml` and `secrets.json` are written with
mode `0600`.

### Environment variables

| Variable | Effect |
|---|---|
| `NINEAIHUB_HOME=/path` | Use one directory for everything: `config.toml`, `providers/`, `9aihub.db`, `secrets.json`. Good for portable installs, tests and containers. |
| `RUST_LOG` | Log filter for the CLI, e.g. `RUST_LOG=debug` or `RUST_LOG=info,hub_router=debug`. |
| `NINEAIHUB_SECRETS=file` | Skip the OS keychain and keep API keys in `secrets.json` (`0600`). 9AIHub also falls back to this file automatically, with a warning, when no keychain is reachable. |
| `NINEAIHUB_ALLOWED_HOSTS=a,b` | Extra `Host` header names to serve (all other non-loopback names get `421`). Only needed with remote binding. |
| `NINEAIHUB_VIEW_HOSTS=a,b` | Extra host names for the read-only dashboard (`/view/*` and static UI only; never `/api/*` or `/v1/*`). Adds to `view_hosts`. |
| `NINEAIHUB_BRIDGE_PATH=dirs` | Directories (same format as `PATH`) searched for CLI Bridge executables instead of `PATH`. See [cli-bridge.md](cli-bridge.md). |
| `NINEAIHUB_SERVER=1`, `NINEAIHUB_PUBLIC_URL=https://…`, `NINEAIHUB_TRUSTED_PROXIES=a,b` | Server mode for a company hub behind a reverse proxy (same as `[server]` and `9aihub serve --server --public-url …`). See [server-mode.md](server-mode.md). |
| `NINEAIHUB_SECRETS_KEY=hex` / `NINEAIHUB_SECRETS_KEY_FILE=path` | Encrypt `secrets.json` at rest (XChaCha20-Poly1305) with this 32-byte key (64 hex chars or base64; `openssl rand -hex 32`). Takes precedence over the keychain. Required in server mode. |
| `NINEAIHUB_HOST`, `NINEAIHUB_PORT` | Bind address for `9aihub serve` (same as `--host` / `--port`). |
| `NINEAIHUB_DEV_CORS=1` | Allow the Vite dev-server origins (`http://localhost:1420`, `http://127.0.0.1:1420`) in release builds. Debug builds always allow them. |

### Secrets backend

On first use 9AIHub probes the OS keychain and records the result (`keychain` or `file`) in a
`secrets-backend` file next to `secrets.json`. Later runs reuse the recorded backend even if keychain
availability changes (a locked keychain, an SSH session), so stored keys never silently disappear.
If a key is missing from the recorded backend, the other backend is checked and the key is migrated.
If the recorded backend is the keychain and it is unavailable for one run, keys go to the file for
that run and move to the keychain on a later run. `9aihub doctor` shows the backend and where the
choice came from. Delete `secrets-backend` to probe again.

## Reference

```toml
# Address to bind. Keep 127.0.0.1: v0.1 has no remote-access mode.
host = "127.0.0.1"
port = 31391

# Proxy key that AI tools send on /v1/* (`Authorization: Bearer sk-hub-…` or `x-api-key`).
# `9aihub connect` writes it into tool configs. It is NOT accepted on the admin API.
# Generated on first run; if you blank it, a new one is generated on next start.
api_key = "sk-hub-…"

# Admin token for /api/* (desktop app, CLI, `?token=` in the browser UI). Never written into
# tool configs; /api/* also only answers loopback requests without Forwarded/X-Forwarded-For.
# Generated on first run (and for configs from older versions); blank it to regenerate.
admin_token = "sk-hub-admin-…"

# Delete request logs older than this many days.
retention_days = 30

[router]
# Profile used when a client sends a model name that can't be resolved directly.
default_profile = "balanced"

# Glob (`*`) on the client's model name → `hub/<profile>` or `provider/model`.
# Case-insensitive; the longest (most specific) matching pattern wins.
[router.model_map]
"claude-*"          = "hub/balanced"
"claude-haiku-*"    = "hub/cheap"
"gpt-*"             = "openrouter/openai/gpt-6.2-sol"

# Profiles: ordered tiers of `provider/model` targets.
[[router.profiles]]
id = "balanced"
description = "Strong mid-size models, then cheap providers, then local models."

  [[router.profiles.tiers]]
  name = "primary"
  targets = ["anthropic/claude-sonnet-5-5", "openai/gpt-6.2-sol"]

  [[router.profiles.tiers]]
  name = "cheap"
  targets = ["deepseek/deepseek-flash", "gemini/gemini-3.8-flash"]
  daily_budget_usd = 1.50      # optional; omit for no cap

  [[router.profiles.tiers]]
  name = "local"
  targets = ["ollama/qwen3-coder"]

# CLI Bridge (experimental, see cli-bridge.md). One table per bridge id; all keys optional.
[bridges.claude-cli]
enabled = false        # off until you enable it
max_concurrency = 2    # 1..=16
timeout_secs = 300     # 5..=3600
tools = "skip"         # or "ignore"
# command = "/path/to/claude"   # config file only

[squeeze]
enabled = true
min_chars = 400        # tool results shorter than this are left alone
max_chars = 24000      # hard cap per tool result after filtering (head + tail kept)
exempt_tools = []      # extra tool names never to touch, e.g. ["my_mcp_read"]
```

### Top-level keys

| Key | Type | Default | Notes |
|---|---|---|---|
| `host` | string | `"127.0.0.1"` | Binding to anything else exposes your keys' spending power to the network. Don't. |
| `port` | integer | `31391` | |
| `api_key` | string | generated | Proxy key: `sk-hub-` + 32 alphanumerics. `/v1/*` only. `9aihub key --show` prints it. |
| `admin_token` | string | generated | `sk-hub-admin-` + 32 alphanumerics. `/api/*` only (loopback, no proxies). Must differ from `api_key`. |
| `viewer_token` | string | absent | Read-only dashboard token (`sk-hub-view-` + 32 alphanumerics) for `/view/api/*`. Absent = sharing off. Managed by `9aihub share` ([remote-dashboard.md](remote-dashboard.md)). |
| `view_hosts` | string[] | `[]` | Tunnel / proxy host names accepted for `/view/*` and the static dashboard only. |
| `profiles_added` | string[] | `["free"]` | Built-in profiles added after 0.1.0 that were already appended to `router.profiles` once (managed by 9AIHub; a deleted profile is not re-added). |
| `retention_days` | integer | `30` | Request-log retention. |

### `[router]`

| Key | Type | Notes |
|---|---|---|
| `default_profile` | string | Optional, default `"balanced"`. Profile id without the `hub/` prefix. |
| `model_map` | table string → string | Optional. Checked before anything else. |
| `profiles` | array of tables | Optional, defaults to the built-in `best`/`balanced`/`subscription`/`cheap`. If present it is the full list of profiles and **replaces the built-ins**: include them too if you still want them. |
| `recover_tool_calls` | bool | Optional, default `true`. Turn tool calls a model wrote as text (`<tool_call>…`, `[TOOL_CALLS]…`, a JSON block) into real tool calls when the request declared tools ([profiles-and-routing.md](profiles-and-routing.md#tool-call-recovery)). |
| `empty_reply_failover` | bool | Optional, default `true`. A 200 answer with no text and no tool call is retried on the next candidate while one remains ([profiles-and-routing.md](profiles-and-routing.md#empty-reply-failover)). |
| `sticky` | table | Optional. Session stickiness: `enabled` (default `true`), `ttl_secs` (default `3600`, renewed on every turn), `max_sessions` (default `10000`). See [profiles-and-routing.md](profiles-and-routing.md#session-stickiness). |

Every key in `[router]` is optional, so a hand-written section can be as small as a `model_map`;
missing keys take the defaults above.

Each profile: `id` (string, used as `hub/<id>`), `description` (optional), `tiers` (array).
Each tier: `name`, `targets` (array of `provider/model` strings), optional `daily_budget_usd`.

Targets are `provider/model`. For open-catalog providers the model part may contain slashes:
`openrouter/anthropic/claude-sonnet-5.5`, `ollama/llama3.1:8b`.

### `[bridges.<id>]`

Per-bridge settings for `claude-cli`, `codex-cli` and `gemini-cli` ([cli-bridge.md](cli-bridge.md)).
Absent means disabled with the defaults below.

| Key | Type | Default | Notes |
|---|---|---|---|
| `enabled` | bool | `false` | `9aihub bridge enable <id>` sets it. |
| `max_concurrency` | integer | `2` | Concurrent CLI runs (clamped to 1..=16). Extra requests skip the bridge as "busy". |
| `timeout_secs` | integer | `300` | Whole-request limit (clamped to 5..=3600). The CLI's process group is killed when it passes. |
| `tools` | `"skip"` \| `"ignore"` | `"skip"` | Requests carrying client tools skip the bridge, or run with the tools dropped. |
| `command` | string | found on `PATH` | Explicit executable path. Only read from this file, never set over the admin API. |

### `[squeeze]`

See [squeeze.md](squeeze.md). All keys are optional.

### `[catalog]`

The free, signed model & price catalog ([catalog.md](catalog.md)). All keys are optional; the
section is not written while it holds the defaults.

| Key | Type | Default | Notes |
|---|---|---|---|
| `auto_update` | bool | `true` | Check for a newer signed catalog once a day. `NINEAIHUB_CATALOG_AUTO_UPDATE=0\|1` overrides it. |
| `url` | string | official `catalog` branch | `https://` (or `http://localhost`) URL of `catalog.json`; the signature is read from `<url>.sig`. |
| `public_key` | string | built-in key | 64 hex characters: trust another signer (your own catalog). |

### `[guard]`

Runaway Guard ([runaway-guard.md](runaway-guard.md)). All keys are optional; the section is not
written while it holds the defaults.

| Key | Type | Default | Notes |
|---|---|---|---|
| `mode` | `"off"` \| `"warn"` \| `"block"` | `"block"` | `block` warns on the first trigger and blocks after `block_after` triggered requests. |
| `repeat_turns` | integer | `6` | Identical trailing assistant turns (tool call + args + result, or text) that count as a loop. `0` = off. |
| `max_rpm` | integer | `120` | Requests per minute in one session. `0` = off. |
| `session_tokens` | integer | `50000000` | Tokens per session (input + cache + output). `0` = off. Hub keys can override. |
| `session_usd` | float | `20.0` | USD per session. `0` = off. Hub keys can override. |
| `block_after` | integer | `3` | Triggered requests before a block (`1` = block at once). |
| `cooldown_secs` | integer | `600` | How long a block lasts unless resumed. |
| `idle_secs` | integer | `3600` | Sessions idle this long are forgotten. |
| `max_sessions` | integer | `10000` | Sessions tracked at most (oldest unblocked dropped). |
| `block_status` | `"auto"` \| `"429"` \| `"400"` | `"auto"` | `auto`: 429 + `x-should-retry: false`, but 400 for the Responses API (Codex). |

### `[shield]`

Secret Shield ([secret-shield.md](secret-shield.md)).

| Key | Type | Default | Notes |
|---|---|---|---|
| `mode` | `"off"` \| `"mask"` \| `"mask_restore"` | `"mask_restore"` | Mask secrets before requests leave; `mask_restore` also restores placeholders in answers. |
| `allowlist` | list of regexes | `[]` | Detected values matching one are left alone. |
| `mandatory_for_hub_keys` | bool | `false` | Hub-key requests ignore the `x-9aihub-shield: off` opt-out header. |

### `[prove]`

Prove ([prove.md](prove.md)). All keys are optional; the section is not written while it holds the
defaults.

| Key | Type | Default | Notes |
|---|---|---|---|
| `allow_paid` | bool | `false` | Real `prove run`s are refused until this is `true` (they also need `--budget-usd` and `--yes`). |
| `sandbox` | `"auto"` \| `"docker"` \| `"bwrap"` \| `"local"` | `"auto"` | `auto` = docker, then bubblewrap, then local. `run` refuses `local` without `--unsafe-local`. |
| `image` | string | by language | Docker image with the repo's toolchain. |
| `test_cmd` | string | detected | Test command used instead of detection. |
| `prepare_cmd` | string | detected | Dependency fetch command (the only step with network). |
| `timeout_secs` | integer | `600` | Wall-clock limit per command. |
| `output_limit` | integer | `262144` | Bytes of output kept per command (head and tail). |

## Provider overrides

Drop TOML files into `<config dir>/providers/` to add providers or override built-in ones. A file
whose `id` matches a built-in provider replaces it entirely (including its model list). Files load
in file-name order after the built-ins and after the signed catalog, so they always win. Schema: [adding-a-provider.md](adding-a-provider.md).

## Where things are stored

| What | Where |
|---|---|
| Settings, profiles, proxy key, admin token | `config.toml` |
| Chosen secrets backend | `secrets-backend` next to `secrets.json` |
| Provider accounts (id, provider, label, enabled, base URL override) | `9aihub.db` (SQLite) |
| Provider API keys | OS keychain (service `9aihub`), or `secrets.json` when using the file backend |
| Request logs: model, route, tokens, cost, latency, savings, route reason | `9aihub.db`. Never prompt or response bodies. |
| Last good signed catalog and its check state | `<data dir>/catalog/` (`catalog.json`, `catalog.json.sig`, `state.json`) |
| Client config backups | Next to the client's file: `<file>.9aihub.bak`, plus a `<file>.9aihub.json` record of what was changed |
