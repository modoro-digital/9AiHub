# CLI Bridge (experimental)

The CLI Bridge lets 9AIHub use the subscription you already pay for (Claude Pro/Max, ChatGPT
Plus/Pro, a Google account for Gemini) by running **your own installed, unmodified official CLI**
as a subprocess:

| Bridge id | CLI | Sign in with | Headless mode used |
|---|---|---|---|
| `claude-cli` | Claude Code (`claude`) | `claude login` | `claude -p --output-format stream-json` |
| `codex-cli` | Codex CLI (`codex`) | `codex login` | `codex exec --json` |
| `gemini-cli` | Gemini CLI (`gemini`) | run `gemini` once and pick "Login with Google" | `gemini --output-format stream-json` |

Design and alternatives: [ADR-009](../.10x/adrs/009-cli-bridge.md).

> **Your responsibility.** The bridge runs your official CLI. You are responsible for following your
> vendor's terms. It is meant for personal, interactive-rate use: one person, one machine, requests
> you would otherwise type yourself. Do not use it to resell, share or automate bulk traffic on a
> consumer plan.

## What 9AIHub does and does not do

- It **never reads, copies, stores, refreshes or proxies** any vendor OAuth token or credential
  file (`~/.claude/.credentials.json`, `~/.codex/auth.json`, `~/.gemini/oauth_creds.json`,
  keychain entries). The CLI signs in through the vendor's own flow and keeps its own credentials.
  A test (`crates/hub-server/tests/bridge_credentials.rs`) puts canary credential files in a fake
  HOME and checks that their access time never changes and that the canary never shows up in
  responses, logs, the database, or the CLI's arguments, stdin or environment.
- It starts the CLI in a fresh, **empty temporary directory**, with the CLI's own tools turned off
  or restricted (below), writes one prompt to its stdin, reads the JSON event stream from stdout,
  and kills the CLI's whole process group when the request ends, times out or the client
  disconnects.
- It is **off by default**. Nothing runs until you enable a bridge.
- It is **local only**. Requests that come through the public host, a tunnel, any proxy header
  (`Forwarded`, `X-Forwarded-For`) or a non-loopback peer skip every bridge (the route reason says
  why). Only the owner's local proxy key reaches a bridge: hub-issued keys (`sk-hub-u-…`) and
  signed-in remote accounts never do.

## Turn it on

```sh
claude login                     # once, in a terminal, the vendor's own sign-in
9aihub bridge list               # detection status, version, enabled, limits
9aihub bridge test claude-cli    # one tiny prompt through the CLI (works while disabled)
9aihub bridge enable claude-cli
```

Then send requests to `hub/subscription`, or add `claude-cli/default` (or `claude-cli/sonnet`,
`codex-cli/default`, `gemini-cli/flash`, …) to any profile tier. In the desktop app the same
controls are under **Providers → Subscriptions (experimental)**.

`9aihub bridge enable|disable` uses the admin API when the hub is running and edits `config.toml`
otherwise.

### The `hub/subscription` profile

A built-in profile that tries `claude-cli/default`, `codex-cli/default`, `gemini-cli/default` in
that order, then falls back to the `balanced` tiers (paid keys, cheap, local). Disabled or missing
bridges are skipped, so with no bridge enabled it behaves like `hub/balanced`. Existing profiles and
the default profile are unchanged.

## Configuration

```toml
[bridges.claude-cli]
enabled = true          # default false
max_concurrency = 2     # CLI runs at once for this bridge (1..=16); more → "busy", fall back
timeout_secs = 300      # whole-request limit (5..=3600); then the process group is killed
tools = "skip"          # "skip" (default): requests with client tools skip this bridge
                        # "ignore": run anyway, the tool definitions are dropped
command = "/opt/claude/bin/claude"   # optional: explicit path, config file only
```

`command` can only be set in `config.toml`, never over the admin API. Without it the CLI is found
on `PATH`; set `NINEAIHUB_BRIDGE_PATH` (same format as `PATH`) to search a different list of
directories.

## How a request is translated

- The conversation (system prompt, user and assistant turns) becomes **one text prompt** written to
  stdin. A single user message is passed verbatim. Longer conversations are rendered as `[System]`,
  `[User]`, `[Assistant]` sections. Earlier tool calls and results are flattened into text (clipped
  at 8000 characters each); images become `[image omitted]`.
- **Client tools are not passed through.** The CLIs are agents with their own tools, not a raw model
  API, so a request that carries `tools` skips the bridge by default (route reason:
  `skipped: request has client tools …`). Use `tools = "ignore"` only for clients that always send
  tools but don't need them.
- Streaming works: text deltas from the CLI's event stream become normal SSE deltas in whichever
  client format you use (Anthropic Messages, OpenAI Chat, Responses).
- Usage tokens are read from the CLI's final event when it reports them. **Cost is always $0**; the
  request log marks the row `billing = "subscription"` and the desktop Live view shows a
  "Subscription" badge instead of a price.

## Flags used per CLI

Verified on 2026-12-21. Flags are newer in some CLI versions; update the CLI if a test fails with
"unknown option".

**Claude Code** ([CLI reference](https://code.claude.com/docs/en/cli-reference),
[headless](https://code.claude.com/docs/en/headless))

```
claude -p --output-format stream-json --verbose --include-partial-messages
       --tools "" --disallowedTools "*" --strict-mcp-config
       --permission-mode dontAsk --no-session-persistence [--model <alias>]
```

All built-in tools and MCP servers are off. `--bare` is deliberately **not** used: bare mode skips
the claude.ai login and would need an API key, which defeats the purpose.

**Codex** ([`codex-rs/exec/src/cli.rs`](https://github.com/openai/codex/blob/main/codex-rs/exec/src/cli.rs),
[`exec_events.rs`](https://github.com/openai/codex/blob/main/codex-rs/exec/src/exec_events.rs))

```
codex exec --json --sandbox read-only --skip-git-repo-check --ephemeral --color never [--model <id>] -
```

Codex has no "no tools" switch; the read-only sandbox stops writes and network, and the working
directory is empty, but its shell tool can still *read* files outside that directory.

**Gemini CLI** ([headless](https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/headless.md),
[CLI reference](https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/cli-reference.md))

```
gemini --output-format stream-json --approval-mode default [--model <alias>] --prompt "<short suffix>"
```

The prompt goes on stdin (Gemini appends `--prompt` to it). In headless mode, tools that need
approval are denied; read-only tools (read file, search) can still run inside the empty directory.

## Errors and fallback

| CLI says | Error class | What happens |
|---|---|---|
| Not logged in, 401, invalid credentials, binary not found | `credential` | Long cooldown; message ends with "(run `claude login` in a terminal)". Falls back. |
| Usage / rate / quota limit, 429 | `rate_limit` | Cooldown, falls back to the next target or tier. |
| Timeout, crash, unknown error | `transient` | Short cooldown, falls back. |
| Busy (concurrency cap reached), request has tools, bridge disabled | (skipped) | No cooldown; the route reason says why and routing moves on. |

As with HTTP providers, fallback only happens **before the first byte** reaches your client.

## Limitations (honest list)

- **Text only.** No client tools, no images in, no structured output. Good for chat, planning and
  review requests, not for driving an agent loop such as Claude Code itself through the hub.
- **Slow to start.** Each request starts a CLI process (often 2–6 s before the first token).
- **Each CLI adds its own system prompt** and may behave differently from the raw model.
- **Vendor terms.** Automated use of consumer plans may break your vendor's terms. Keep it to
  personal, interactive-rate use.
- **Prompt injection.** The CLI is an agent. Its tools are off or restricted and it runs in an
  empty directory, but Codex and Gemini still have read-only tools; don't route untrusted content
  through a bridge if that matters to you.
- **Windows:** the CLI is killed on timeout/disconnect, but grandchild processes it started are not
  (no Job Object yet). Unix kills the whole process group.
- Stream formats change between CLI versions. The parsers ignore unknown events, but a format
  change can still break a bridge; `9aihub bridge test <id>` shows the error.
