# Configuration

9AIHub reads one TOML file, `config.toml`. It is created on first run with defaults, a freshly
generated client key, and the three built-in profiles written out in full, so the easiest way to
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

## Reference

```toml
# Address to bind. Keep 127.0.0.1: v0.1 has no remote-access mode.
host = "127.0.0.1"
port = 31391

# Local key that clients and the admin API must send
# (`Authorization: Bearer sk-hub-…` or `x-api-key: sk-hub-…`).
# Generated on first run; if you blank it, a new one is generated on next start.
api_key = "sk-hub-…"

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
| `api_key` | string | generated | `sk-hub-` + 32 alphanumerics. `9aihub key --show` prints it. |
| `retention_days` | integer | `30` | Request-log retention. |

### `[router]`

| Key | Type | Notes |
|---|---|---|
| `default_profile` | string | Optional, default `"balanced"`. Profile id without the `hub/` prefix. |
| `model_map` | table string → string | Optional. Checked before anything else. |
| `profiles` | array of tables | Optional, defaults to the built-in `best`/`balanced`/`cheap`. If present it is the full list of profiles and **replaces the built-ins**: include `best`/`balanced`/`cheap` too if you still want them. |

Every key in `[router]` is optional, so a hand-written section can be as small as a `model_map`;
missing keys take the defaults above.

Each profile: `id` (string, used as `hub/<id>`), `description` (optional), `tiers` (array).
Each tier: `name`, `targets` (array of `provider/model` strings), optional `daily_budget_usd`.

Targets are `provider/model`. For open-catalog providers the model part may contain slashes:
`openrouter/anthropic/claude-sonnet-5.5`, `ollama/llama3.1:8b`.

### `[squeeze]`

See [squeeze.md](squeeze.md). All keys are optional.

## Provider overrides

Drop TOML files into `<config dir>/providers/` to add providers or override built-in ones. A file
whose `id` matches a built-in provider replaces it entirely (including its model list). Files load
in file-name order after the built-ins. Schema: [adding-a-provider.md](adding-a-provider.md).

## Where things are stored

| What | Where |
|---|---|
| Settings, profiles, client key | `config.toml` |
| Provider accounts (id, provider, label, enabled, base URL override) | `9aihub.db` (SQLite) |
| Provider API keys | OS keychain (service `9aihub`), or `secrets.json` when using the file backend |
| Request logs: model, route, tokens, cost, latency, savings, route reason | `9aihub.db`. Never prompt or response bodies. |
| Client config backups | Next to the client's file: `<file>.9aihub.bak`, plus a `<file>.9aihub.json` record of what was changed |
