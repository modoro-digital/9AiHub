<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**The AI router you can actually run at work.**

**Built in Rust 🦀.** One local endpoint for Claude Code, Codex, Cline, OpenCode and more.

A single ~15 MB native binary, memory-safe, about 26 MB of RAM at idle. No Node, no Docker required.<br>
Smart fallback, multi-account keys, explainable routing, and fewer tokens spent on noisy tool output.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Quick start](#quick-start) · [Features](#features) · [Team / VPS](#run-it-for-your-team-vps--docker) · [Supported tools](#supported-tools) · [Providers](#providers) · [FAQ](#faq) · [Changelog](CHANGELOG.md)

🇬🇧 **English** · [🇨🇳 简体中文](docs/i18n/README.zh-CN.md) · [🇯🇵 日本語](docs/i18n/README.ja.md) · [🇰🇷 한국어](docs/i18n/README.ko.md) · [🇪🇸 Español](docs/i18n/README.es.md) · [🇧🇷 Português (Brasil)](docs/i18n/README.pt-BR.md) · [🇷🇺 Русский](docs/i18n/README.ru.md) · [🇩🇪 Deutsch](docs/i18n/README.de.md) · [🇫🇷 Français](docs/i18n/README.fr.md) · [🇻🇳 Tiếng Việt](docs/i18n/README.vi.md) · [🇮🇩 Bahasa Indonesia](docs/i18n/README.id.md)

![9AIHub desktop app: overview](docs/images/overview.png)

</div>

> **Status: v0.2.** Router, CLI and desktop app work end to end with API keys from 22 providers
> (118 on `main`, shipping in the next release) and 13 coding tools. It is early software: expect rough
> edges and possible config changes before 1.0.
> Bugs and ideas are welcome in [Issues](https://github.com/modoro-digital/9AiHub/issues).

**What's in the download vs. on `main`**

| | v0.2.0 download | `main` (next release) |
|---|:---:|:---:|
| Router, fallback tiers, multi-account keys, Squeeze, savings ledger, budgets | ✅ | ✅ |
| Desktop app, web dashboard, read-only sharing, Codex via `/v1/responses` | ✅ | ✅ |
| Providers | 22 | 118 |
| Free tiers + `hub/free` profile | | ✅ |
| [Quota tracking](#quota-tracking) and [combo models](#combo-models) | | ✅ |
| [Accounts, hub keys with limits, your own domain](#remote-access-accounts-and-hub-keys) | | ✅ |
| [Team hub on a VPS (Docker + HTTPS)](#run-it-for-your-team-vps--docker) | | ✅ |
| [CLI Bridge](#cli-bridge-experimental-opt-in) (experimental) | | ✅ |

To try `main` today, build from source (see [Install](#1-install)).

---

## Why 9AIHub

You use Claude Code in one terminal, OpenCode in another, Cline in your editor. Each one wants its
own key, its own base URL, its own config file. When one key hits a rate limit, your agent stalls.
When you want to know what all of this costs, you open five dashboards.

| The problem | What 9AIHub does |
|---|---|
| Every tool needs separate setup | `9aihub connect claude-code` writes the config for you, with a backup. `9aihub disconnect` puts it back. |
| One 429 and your agent stops | **Profiles** fall back across tiers and providers before the first byte reaches your tool. |
| "Why did it use *that* model?" | Every request records **why** it was routed where it was: which candidates were skipped and the reason. |
| Several keys for one provider | **Multi-account** round-robin with per-key cooldowns. A rate-limited key rests; the others keep working. |
| Agents paste huge `git diff`, test and build logs into context | **Squeeze** compresses noisy tool output before it is sent. It never touches file reads. |
| No idea what you spend | A **savings ledger** tracks tokens, cost, and what Squeeze saved, per request and per day. |
| Runaway spend | **Daily budgets** per tier. When a tier hits its cap, routing moves on to the next tier. |

Proxy speed is not the selling point here. Your latency comes from the model, not the router. The point
is setup in one command, routing you can explain, and costs you can see.

## How it works

```
  Claude Code ─┐                    ┌───────────────── 9aihub (127.0.0.1:31391) ─────────────────┐
  OpenCode    ─┤  OpenAI Chat or    │                                                             │
  Cline       ─┼─ Anthropic ───────▶│  decode ─▶ Squeeze ─▶ Router ─▶ translate ─▶ upstream call   │
  Qwen Code   ─┤  Messages          │   (IR)    (tool output)  │       (wire format)              │
  Codex CLI   ─┘  or Responses      │                          │                                  │
                                    │        ledger: tokens · cost · savings · route reason      │
                                    └──────────────────────────┼──────────────────────────────────┘
                                                               │  profile hub/balanced
                         ┌─────────────────────────────────────┼──────────────────────────┐
                         ▼                                     ▼                          ▼
                 tier "primary"                         tier "cheap"                tier "local"
        Anthropic · OpenAI · Gemini · OpenRouter   DeepSeek · Haiku · Luna · …     Ollama
```

1. Your tool sends a normal OpenAI Chat Completions, OpenAI Responses or Anthropic Messages request.
2. 9AIHub decodes it into one internal format, Squeezes the tool results, and picks an ordered list
   of candidates from your profile.
3. It translates the request to the provider's wire format (OpenAI, Anthropic or Gemini), streams the
   answer back in *your tool's* format, and logs metadata to a local SQLite ledger.

## Quick start

### 1. Install

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **Prebuilt binaries** for Linux (x86_64, aarch64), macOS (Intel, Apple Silicon) and Windows (x86_64)
  are attached to each [GitHub Release](https://github.com/modoro-digital/9AiHub/releases), with SHA-256 sums.
- **Desktop app** installers (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) are on the same release page.
  They are unsigned for now.
- **Homebrew** (macOS and Linux, CLI with the dashboard built in):
  `brew install modoro-digital/tap/9aihub`, then `9aihub serve` or `brew services start nineaihub`.
  If brew reports that the tap does not exist, it has not been published yet: use the prebuilt
  binaries meanwhile. The desktop app has no cask yet because it is not signed or notarized, and
  Homebrew does not accept casks that fail macOS Gatekeeper checks
  ([details](docs/getting-started.md#homebrew)).

#### Opening the unsigned desktop app

The desktop builds are not code-signed yet, so your OS will warn the first time you open them.
Verify the SHA-256 sum from the release page first if you want to be sure the file is ours.

- **macOS:** open the `.dmg` and drag 9AIHub to Applications, then open it once. macOS blocks it.
  Go to **System Settings → Privacy & Security**, scroll down and click **Open Anyway**, then confirm.
  (On macOS 15 Sequoia and later, right-click → Open no longer works for unsigned apps.)
  If macOS says the app "is damaged", run `xattr -dr com.apple.quarantine /Applications/9AIHub.app` once.
- **Windows:** SmartScreen shows "Windows protected your PC". Click **More info**, then **Run anyway**.
- **Linux:** `chmod +x 9AIHub_*.AppImage` and run it, or install the `.deb`.

Prefer not to run unsigned apps? Use the CLI (Homebrew or `cargo install` above) and open the dashboard
in your browser at `http://127.0.0.1:31391/`.

### 2. Run it, add a key, connect your tool

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Restart `claude`, run `/status`, and you should see the 9AIHub base URL. That's it.
Add more keys (`openai`, `gemini`, `openrouter`, `deepseek`) and the default `hub/balanced` profile
starts using them as fallbacks.

Full walkthrough: [docs/getting-started.md](docs/getting-started.md).

### CLI at a glance

| Command | What it does |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Run the router (default command) |
| `9aihub connect <client>` | Configure a client to use 9AIHub (auto clients), or print exact manual steps |
| `9aihub disconnect <client>` | Remove only what 9AIHub wrote and restore overwritten values |
| `9aihub clients` | List supported clients: detected, connected, auto or manual |
| `9aihub status` | Show whether the router is running, its address, and today's numbers |
| `9aihub key [--show]` | Print your local `sk-hub-…` client key (masked unless `--show`) |
| `9aihub key create\|list\|revoke` | Hub-issued keys (`sk-hub-u-…`) with token, spend, rate and model limits |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Accounts for the web dashboard (owner + basic accounts) |
| `9aihub public setup\|status\|stop` | Public access on your own domain through a Cloudflare Tunnel (off by default) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Add a provider account; the key is read from stdin (or prompted for) |
| `9aihub providers` | List providers and your configured accounts |
| `9aihub prove scan\|tasks\|run\|report` | Prove: replay your own commits on several models, graded by your tests (`scan` and `run --dry-run` are free) |
| `9aihub doctor [--network]` | Check config, port, database, secrets and client setup; `--network` also sends a tiny test request per account |

## Features

### Profiles: pick a strategy, not a model

Send the model name `hub/<profile>` and 9AIHub walks the profile's tiers in order. Inside a tier,
targets are tried in order, and each provider's accounts are rotated round-robin. Send a concrete name
instead (`anthropic/claude-sonnet-5-5`, or just `claude-sonnet-5-5`) to bypass profiles.

**`hub/best`**: strongest models first; falls back only on failure.

| Tier | Targets |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (direct, then via OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 via OpenRouter |

**`hub/balanced`** (default): strong mid-size models, then cheap providers, then local.

| Tier | Targets |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (direct, then via OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (direct, then OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: cheapest capable models first, then local.

| Tier | Targets |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (direct and via OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/free`** *(on `main`, next release)*: official free tiers only, strongest free coding models first, then local. Costed at $0.

| Tier | Targets |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

### Code for free

> **Coming in the next release.** `hub/free` and the free-tier providers below are on `main` but not
> in the v0.2.0 download yet. Build from source to try them today.

`hub/free` routes only to models listed in a provider's official free tier, so you can run a coding
agent without a card. Get one or more of these keys (all free, no subscription tokens involved):

| Key | Where | What you get |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro, GLM-5.3 on a trial with no per-token charge (~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | Gemini 3.8 Flash and 3.5 Flash-Lite on a key without billing (small daily caps) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B and GPT-OSS 120B, about 1M tokens/day |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS and Qwen 3.8 27B, 100 requests/day per model |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | `:free` models such as GLM-5.3, 50 requests/day (1,000 after a $10 top-up) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, free until rate limits |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, small daily caps |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

The desktop app's **Providers → Free tier** filter lists every free tier with its limits and a
sign-up link. Requests routed through `hub/free` are recorded at $0 for free-tier models; the same
model reached any other way (for example `gemini/gemini-3.8-flash` directly) keeps its paid price,
because Gemini, Groq and Cerebras bill the same model ids on paid keys. Free tiers change often and
are rate limited: add several providers so `hub/free` can fall back, and keep local models as the
last tier.

Profiles are plain config: edit them, add your own, set a per-tier daily budget.
Details: [docs/profiles-and-routing.md](docs/profiles-and-routing.md).

### Explainable routing

Each request in the log carries a route reason, for example:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Errors are classified before deciding what to do. Auth and quota failures cool down **that key**;
rate limits back off **that key and model**; 5xx and timeouts get a short cooldown; a bad request is
returned to you verbatim and never cools down a healthy key. Fallback only happens before the first
token is streamed, so you never get half an answer from one model and half from another.

### Routing that keeps agents working

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

- **Session stickiness.** Follow-up turns of a conversation go to the same key and model as the
  previous turn while it is healthy, so Anthropic, OpenAI, DeepSeek and Gemini prompt caches keep
  hitting. Claude Code's session id, Codex's session id and `prompt_cache_key` are used when sent;
  otherwise a hash of the conversation start. Only hashes, in memory, for an hour.
- **Tool-call recovery.** When a cheap or open model writes a tool call as text (`<tool_call>…`,
  `[TOOL_CALLS]…`, a JSON block), the hub turns it into a real tool call for your client, but only
  if it names a declared tool and its arguments fit the schema. Otherwise the text is left alone.
- **Empty-reply failover.** A 200 answer with no text and no tool call is retried on the next
  candidate before anything reaches your tool, streams included.

Details: [docs/profiles-and-routing.md](docs/profiles-and-routing.md#session-stickiness).

### Runaway Guard: stop agents that loop

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

Agents sometimes get stuck: the same tool call with the same arguments and the same result, over and
over, or a session that burns tokens far beyond any normal task. The hub watches each agent session
(hashes only, in memory) for repeated identical turns (6 by default), more than 120 requests a
minute, or more than 50 M tokens / $20 in one session. The first time it **warns** (route note,
`x-9aihub-guard: warn`, dashboard); if the loop goes on it **blocks** the session for 10 minutes
with a clear error in your tool's own format: *"9AIHub Runaway Guard stopped this session: … Resume
in the dashboard or wait 10 min."* Blocked requests never reach a provider. Resume from the
dashboard's Guard panel or with `9aihub guard resume <id>`; hub keys can carry their own session
caps. Details: [docs/runaway-guard.md](docs/runaway-guard.md).

### Secret Shield: keys never leave your machine

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

Before a request goes upstream, the hub masks API keys and tokens it finds in prompts and tool
results (OpenAI, Anthropic, Google, AWS, GitHub, Slack, Stripe, JWTs, private keys, high-entropy
`.env` secrets, 9AIHub keys, and every provider key stored in the hub by exact match) with stable
placeholders such as `[REDACTED:openai_key:3f2a]`. When the model writes a placeholder back (say, an
agent writing your `.env`), the hub restores the real value on the way to your tool, streams
included. The map lives only for that request. The route reason says `shield: masked 2 secrets`; the
dashboard counts types, never values. `[shield] mode = "off" | "mask" | "mask_restore"`, allowlist
patterns, and on a server it can be made mandatory for hub keys.
Details: [docs/secret-shield.md](docs/secret-shield.md).

### Prove: the cheapest model that can do *your* work

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

Benchmarks say little about your codebase. `9aihub prove scan` walks your git history and picks
commits that change code and tests together, then checks each one in a throwaway copy: the commit's
tests must fail on the parent and pass on the commit (twice, to drop flaky ones). It costs nothing
and sends your code nowhere. `9aihub prove run --models a/x,b/y --dry-run` shows the plan and a cost estimate
from the catalog prices. A real run replays the tasks on every model through the hub with the same
built-in harness (the model's commands run in a Docker or bubblewrap sandbox with no network),
grades every attempt with the commit's original tests, and `9aihub prove report` shows pass rate
with a 95% interval, cost per solved task and median time per model.

**Real runs spend money and send your code to the models you list, so they are off by default.**
They need `[prove] allow_paid = true`, an explicit `--budget-usd` (enforced by a temporary hub key
that is revoked afterwards) and `--yes`. Details: [docs/prove.md](docs/prove.md).

### Squeeze: smaller tool output, same signal

Coding agents paste raw command output into context: 300-line passing test runs, `npm install`
progress, recursive listings, giant diffs. Squeeze rewrites those tool results before they go
upstream: it strips ANSI and progress redraws, keeps failing tests and drops passing ones, summarizes
listings, dedupes repeated build lines, and caps oversized output with head + tail.

On our 10 recorded real-world fixtures (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`), Squeeze cuts the tool-result text by **82.6%** in total (from 64%
to 99.6% per fixture; `git diff` 32%). Those fixtures are deliberately noisy. A real session also
carries system prompts, code, and file reads that Squeeze never touches, so **expect much less per
session: the design target is roughly 20 to 40% fewer input tokens on tool-heavy agent sessions.**
We have not benchmarked full sessions yet; treat that range as a goal, not a measurement.

Squeeze **never** modifies file-read tools (`Read`, `read_file`, `view`, …) or `cat`/`head`/`sed`
style commands, because your agent's next Edit call must match those bytes exactly. Short errors
(under 4,000 characters) pass through untouched. Output is never made longer.
Details: [docs/squeeze.md](docs/squeeze.md).

### Savings ledger

Every request records tokens in/out, cache reads/writes, cost (from the provider's TOML pricing),
tokens saved by Squeeze and the dollar value of that saving. The desktop app shows totals for
today, 7 and 30 days.

### Multi-account round-robin

Add several keys for the same provider (`--label work`, `--label personal`). The router rotates
between them and tracks health per key: cooldown state, last error, latency, success and failure counts.

### Quota tracking

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

The **Quota** page shows how much of each provider key and each hub key is used and when it
resets, with a warning at 80 %. Numbers come from the rate-limit headers providers already send
(OpenAI, Anthropic, Groq and other OpenAI-style APIs, and OpenRouter on `429`), from OpenRouter's
and DeepSeek's key-info endpoints if you turn that on, or from limits you enter yourself (daily or
monthly requests, tokens or dollars, with a reset hour, day and timezone), counted by the hub.
An exhausted key is skipped until it resets. The hub never spends a request to check quota and
never reads subscription tokens. Details: [docs/quota.md](docs/quota.md).

### Combo models

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

Name your own model, such as `my-coder`, and give it an ordered list of `provider/model` targets
with a fallback, weighted round-robin or cheapest-first strategy. Any client can call it on `/v1`,
it is listed in `/v1/models`, and hub-key model allowlists apply to its targets too.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

Manage combos on the **Combos** page (drag to reorder, test which target answers) or with
`9aihub combo add|list|rm|test`. Details: [docs/combos.md](docs/combos.md).

### Decision router (experimental, off by default)

A combo with the `decision` strategy first asks a small decision model whether the task is easy or
hard, once per session: easy work goes to the combo's cheap targets, hard work to its strong ones.
On a timeout, an error or low confidence the strong targets go first. Use a local decider
([Ollaya](https://github.com/ollaya-dev/ollaya), or any chat model through Ollama) or hosted
[TypeSafe Jev](https://docs.typesafe.ai/models) directly or through OpenRouter. Only a short,
Secret-Shield-masked excerpt of the latest user message is sent, and never when the client sent
`x-9aihub-shield: off`. Each decision call is its own ledger row, so its cost shows up.

```sh
9aihub combo add auto anthropic/claude-sonnet-5-5@hard deepseek/deepseek-flash@easy --strategy decision
```

Turn it on in **Settings → Decision router**. Details: [docs/decision-router.md](docs/decision-router.md).

### Free model & price updates

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

New models, price changes, context windows and free tiers reach your hub the day they are merged,
without upgrading. Other routers sell this as a subscription; here it is free. Every change to
[`providers/`](providers/) is built into a signed catalog; the hub checks it once a day, verifies
the Ed25519 signature, refuses older or oversized files, and keeps the last good copy when offline.
It only updates data: it never changes the endpoint or auth of a provider you already use, and your
own provider files always win. The request is anonymous (no ids, no telemetry). Turn it off with
`[catalog] auto_update = false`, or see the version and **Check now** under **Settings → Model catalog**
and in `9aihub catalog status|update`. Signed updates switch on in the first release that ships the
catalog's public key. Details: [docs/catalog.md](docs/catalog.md).

### Budgets

Set `daily_budget_usd` on any tier. Once today's spend on that tier reaches the cap, the tier is
skipped (and the route reason says so) until the next day.

### Desktop app

A Tauri 2 tray app (React + TypeScript) with the router running in-process: overview, live request
stream with route reasons, providers and keys, profiles, one-click client connect, settings,
and a ⌘K command palette. Closing the window keeps the router running in the tray.

![Live requests](docs/images/live.png)

Details: [docs/desktop.md](docs/desktop.md).

### Web dashboard and read-only sharing

`9aihub serve` also serves the dashboard at `http://127.0.0.1:31391/`. `9aihub share` prints a
**view-only link** for another device on your network: live flow, usage and provider health, but no
keys, prompts or settings. Revoke it any time with `9aihub share --revoke`.
Details: [docs/remote-dashboard.md](docs/remote-dashboard.md).

### Remote access, accounts and hub keys

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

Use the hub from anywhere at your own domain (`https://hub.example.com`). In **Settings › Public
access**, paste a Cloudflare API token, pick a zone and a subdomain, and the hub sets up a
Cloudflare Tunnel and its DNS record. It runs your installed `cloudflared`; nothing is bundled.
No domain? Use a quick `trycloudflare.com` tunnel instead. Public access is off by default, and
nothing on the public host name is anonymous:

- **Accounts.** The owner gets the full dashboard after signing in (argon2id password plus optional
  TOTP 2FA). Basic accounts you create see their own keys' usage and can chat through their keys.
- **Hub keys** (`sk-hub-u-…`). Give each person or tool its own key, with daily and monthly token
  caps, USD caps, requests per minute, model globs and an expiry. Over a limit, a request gets `429`
  or `403` in the client's own error format, naming the limit and when it resets. Keys are stored as
  hashes, shown once, and revoked instantly. The Keys page shows a usage bar for each limit.
- **Audit log** of sign-ins, failed sign-ins, and key, user and configuration changes, with the
  client's IP.

Details: [docs/remote-access.md](docs/remote-access.md).

### Run it for your team (VPS / Docker)

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

Run one hub for the whole company: the admin adds the provider API keys the company pays for, and
each employee gets an account and their own hub key with token, USD, rate and model limits.
**Server mode** treats every request as public: owner sign-in (+ 2FA) for the dashboard, hub keys
for `/v1`, no admin token over HTTP, and no CLI Bridge (subscriptions are personal). Provider keys
are encrypted at rest with a key you keep outside the data volume. `hub/free` skips NVIDIA NIM and
Cohere trial keys on a server, because their trial terms cover the key owner's own evaluation, not
a shared company hub (the admin can opt back in).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

The `ghcr.io/modoro-digital/9aihub` image is published with the next release. Until then, uncomment
the `build:` line in `deploy/docker-compose.yml` to build the image from this checkout.

Then sign in at `https://hub.example.com`. Without Docker: `9aihub serve --server --public-url
https://hub.example.com` behind any TLS reverse proxy, with the systemd unit in
[`deploy/9aihub.service`](deploy/9aihub.service). Backups, upgrades, key rotation and firewall:
[docs/server-mode.md](docs/server-mode.md).

## Supported tools

| Client | Setup | How |
|---|---|---|
| **Claude Code** | Auto + model mapping | Sets `ANTHROPIC_BASE_URL` and `ANTHROPIC_AUTH_TOKEN` in `~/.claude/settings.json`. Optionally maps the Opus / Sonnet / Haiku tiers, subagents and the startup model to any 9AIHub target (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Auto + model mapping | Adds a `9aihub` provider (`@ai-sdk/openai-compatible`), `model` and optionally `small_model` to `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Auto + model mapping | Adds a `modelProviders.openai` entry, selects the OpenAI auth type and sets `model.name` in `~/.qwen/settings.json`. |
| **Factory Droid** | Auto + model mapping | Adds up to three `9AIHub · <model>` entries to `customModels` in `~/.factory/settings.json`. |
| **Cline**, **Roo Code**, **Kilo Code** | Manual | OpenAI Compatible provider with base URL `http://127.0.0.1:31391/v1` and your `sk-hub-…` key. These extensions keep settings in editor storage, so we can't write them. |
| **Continue** | Manual | A `provider: openai` model with `apiBase` in `~/.continue/config.yaml`. |
| **Zed** | Manual | `language_models.openai_compatible` in Zed's settings; key in the Agent Panel. |
| **Crush**, **Goose**, **Aider** | Manual | Custom completions provider (`crushrc`), OpenAI provider with `OPENAI_HOST` (`goose configure`), or `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Auto + model mapping | Adds a `[model_providers.9aihub]` provider with `wire_api = "responses"` plus `model_provider` and `model` to `~/.codex/config.toml`. Codex talks to 9AIHub's OpenAI **Responses API** (`/v1/responses`), which routes to any provider. |
| **Cursor** | Not supported | Cursor calls custom endpoints from its own servers, so a hub on `127.0.0.1` is unreachable from Cursor. Exposing 9AIHub to the internet is not supported or recommended. |

`connect` backs up the original file once (`<file>.9aihub.bak`), writes atomically, refuses to touch
a file it can't parse, and records exactly what it changed so `disconnect` restores only that.
Per-client details and sources: [docs/clients.md](docs/clients.md).

Any other tool that speaks OpenAI Chat Completions, the OpenAI Responses API (stateless) or Anthropic
Messages works too: point it at
`http://127.0.0.1:31391/v1` (OpenAI) or `http://127.0.0.1:31391` (Anthropic) with your `sk-hub-…` key.

<a id="providers"></a>

## Supported providers

Generated from [`providers/*.toml`](providers/) on `main`: 118 API and local providers, of which 22 ship in v0.2.0
and the rest in the next release (the three opt-in CLI Bridge entries are covered under
[CLI Bridge](#cli-bridge-experimental-opt-in)). Prices and model lists were verified on 2026-12-21 and 2026-12-22.
"Catalog prices" means the price and context window come from the models.dev catalog, not from the
provider's own price page: treat them as approximate. "Costed at $0" means no per-token price is
recorded, so spend on that provider is under-reported.

**At a glance (118 on `main`; ✅ = also in the v0.2.0 download):**

- **Model labs (16):** OpenAI ✅, Anthropic ✅, Google Gemini ✅, xAI ✅, Mistral ✅, Cohere ✅, DeepSeek ✅, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **Fast inference & GPU clouds (28):** Groq ✅, Cerebras ✅, Fireworks ✅, Together ✅, Hyperbolic ✅, Nebius ✅, Chutes ✅, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **Gateways & aggregators (13):** OpenRouter ✅, NVIDIA NIM ✅, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **Hyperscalers & platforms (8):** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **Europe (8):** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **China & Asia (22):** Qwen (Model Studio ✅, Bailian), Z.ai ✅ / Zhipu, Moonshot Kimi ✅ (+ China), MiniMax ✅ (+ China), SiliconFlow ✅ (+ China), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **Local servers, no key (23):** Ollama ✅, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

Full list with ids, tiers, model counts and free tiers:

| Provider | Id | In v0.2.0 | Default tier | Wire format | Models listed | Free tier | Notes |
|---|---|:---:|---|---|---|---|---|
| Abacus.AI RouteLLM | `abacus` | | paid | `openai-chat` | 4 | | Open catalog; catalog prices |
| AI/ML API | `aimlapi` | | paid | `openai-chat` | 4 | | Open catalog; catalog prices |
| AI21 Labs (Jamba) | `ai21` | | paid | `openai-chat` | 2 | Trial credit | Max 4,096 output tokens; no streaming with tools |
| Alibaba Cloud Bailian (Qwen, China) | `dashscope-cn` | | cheap | `openai-chat` | 3 | | China (Beijing) region; catalog prices converted from CNY |
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | ✅ | cheap | `openai-chat` | 3 | | International (Singapore) region; keys are region-bound |
| Amazon Bedrock (OpenAI-compatible) | `bedrock` | | paid | `openai-chat` | 1 | | Bedrock API key; us-east-1 (override base URL for other regions) |
| Amazon Nova Developer API | `amazon-nova` | | paid | `openai-chat` | 2 | | Nova developer API (not Bedrock); prices unpublished (costed at $0) |
| Anthropic | `anthropic` | ✅ | paid | `anthropic-messages` | 4 | | |
| Arcee AI | `arcee` | | paid | `openai-chat` | 4 | | Open catalog; catalog prices |
| Azure OpenAI (v1 API) | `azure-openai` | | paid | `openai-chat` | 0 | | Set `--base-url` to your resource; model = deployment name (costed at $0) |
| Baidu Qianfan (ERNIE) | `qianfan` | | cheap | `openai-chat` | 3 | | China; `path` override (`/v2/chat/completions`); ERNIE unpriced (costed at $0) |
| Baseten Model APIs | `baseten` | | cheap | `openai-chat` | 1 | | Open catalog |
| Berget AI | `berget` | | cheap | `openai-chat` | 4 | | EU (Sweden); catalog prices converted from EUR/SEK |
| BytePlus ModelArk | `byteplus` | | cheap | `openai-chat` | 3 | | `path` override (`/api/v3/chat/completions`); catalog prices |
| Cerebras | `cerebras` | ✅ | cheap | `openai-chat` | 3 | Yes (`hub/free`) | Paid-tier context limits |
| Chutes | `chutes` | ✅ | paid | `openai-chat` | 4 | | Open catalog |
| CloudFerro Sherlock | `cloudferro` | | cheap | `openai-chat` | 3 | | EU; catalog prices |
| Cloudflare Workers AI | `cloudflare-workers-ai` | | cheap | `openai-chat` | 4 | | Set `--base-url` with your account id; catalog prices |
| Cohere | `cohere` | ✅ | free | `openai-chat` | 1 | Yes (`hub/free`) | OpenAI Compatibility API; Command A+ free until rate limits |
| Cortecs | `cortecs` | | paid | `openai-chat` | 3 | | EU router; catalog prices |
| Crusoe Managed Inference | `crusoe` | | cheap | `openai-chat` | 3 | | Open catalog; catalog prices |
| DeepInfra | `deepinfra` | | cheap | `openai-chat` | 3 | | Open catalog; `path` override (`/v1/openai/chat/completions`) |
| DeepSeek | `deepseek` | ✅ | cheap | `openai-chat` | 2 | | |
| DigitalOcean Gradient AI | `digitalocean` | | paid | `openai-chat` | 4 | | Model access key; catalog prices |
| Docker Model Runner (local) | `docker-model-runner` | | local | `openai-chat` | 0 | Local | Open catalog; port 12434 (`/engines/v1`); enable host TCP access |
| Doubleword | `doubleword` | | cheap | `openai-chat` | 4 | | Open catalog; catalog prices |
| evroc Think | `evroc` | | cheap | `openai-chat` | 4 | | EU (Sweden); catalog prices converted from EUR/SEK |
| exo (local cluster) | `exo` | | local | `openai-chat` | 0 | Local | Open catalog; port 52415 |
| Featherless | `featherless` | | paid | `openai-chat` | 1 | | Open catalog; tool calling not documented |
| Fireworks AI | `fireworks` | ✅ | paid | `openai-chat` | 4 | | Open catalog: any `accounts/<owner>/models/<model>` path |
| FriendliAI Model APIs | `friendli` | | cheap | `openai-chat` | 4 | | Open catalog; GLM-5.3 at a 10% discount |
| GMI Cloud | `gmicloud` | | paid | `openai-chat` | 4 | | Open catalog; catalog prices |
| Google Gemini | `gemini` | ✅ | paid | `gemini` | 6 | Yes (`hub/free`) | |
| GPT4All (local) | `gpt4all` | | local | `openai-chat` | 0 | Local | Open catalog; port 4891 |
| Groq | `groq` | ✅ | cheap | `openai-chat` | 3 | Yes (`hub/free`) | |
| Hetzner AI Inference | `hetzner` | | cheap | `openai-chat` | 4 | | EU; catalog prices |
| Huawei Cloud ModelArts MaaS | `huawei-maas` | | cheap | `openai-chat` | 3 | | Catalog prices converted from CNY |
| Hugging Face Inference Providers | `huggingface` | | paid | `openai-chat` | 1 | | Open catalog; HF token; listed model pins a provider (`:novita`) |
| Hugging Face TGI (local) | `tgi` | | local | `openai-chat` | 0 | Local | Open catalog; port 8080; upstream in maintenance mode |
| Hyperbolic | `hyperbolic` | ✅ | paid | `openai-chat` | 5 | | Open catalog; tool calling documented for GLM models only |
| Inception (Mercury) | `inception` | | cheap | `openai-chat` | 2 | | Mercury diffusion models; launch discount on Mercury 3 |
| Infomaniak AI Tools | `infomaniak` | | cheap | `openai-chat` | 4 | | Switzerland; set `--base-url` with your product id; catalog prices |
| Jan (local) | `jan` | | local | `openai-chat` | 0 | Local | Open catalog; port 1337; optional key |
| Kilo AI Gateway | `kilo` | | paid | `openai-chat` | 4 | | Open catalog; catalog prices |
| KoboldCpp (local) | `koboldcpp` | | local | `openai-chat` | 0 | Local | Open catalog; port 5001 |
| Lemonade Server (local) | `lemonade` | | local | `openai-chat` | 0 | Local | Open catalog; port 8000; `path` override (`/api/v1/chat/completions`) |
| LiteLLM Proxy (local) | `litellm` | | local | `openai-chat` | 0 | Local | Open catalog; port 4000; key only if the proxy has one |
| llama-swap (local) | `llama-swap` | | local | `openai-chat` | 0 | Local | Open catalog; port 8080 |
| llama.cpp server (local) | `llamacpp` | | local | `openai-chat` | 0 | Local | Open catalog; default port 9931 (older builds: 8080) |
| llamafile (local) | `llamafile` | | local | `openai-chat` | 0 | Local | Open catalog; port 8080 |
| LLM Gateway | `llmgateway` | | paid | `openai-chat` | 4 | | Open catalog; catalog prices |
| LM Studio (local) | `lmstudio` | | local | `openai-chat` | 0 | Local | Open catalog; no key; port 1234 |
| LMDeploy (local) | `lmdeploy` | | local | `openai-chat` | 0 | Local | Open catalog; port 23333 |
| LocalAI (local) | `localai` | | local | `openai-chat` | 0 | Local | Open catalog; port 8080 |
| LongCat (Meituan) | `longcat` | | cheap | `openai-chat` | 2 | | Open catalog; LongCat-2.6 Flash Preview unpriced |
| Meta Model API | `meta` | | paid | `openai-chat` | 3 | | Muse models; catalog prices |
| MiniMax | `minimax` | ✅ | cheap | `anthropic-messages` | 4 | | Anthropic-compatible endpoint |
| MiniMax (China) | `minimax-cn` | | cheap | `anthropic-messages` | 2 | | Anthropic-compatible endpoint; China platform; catalog prices |
| Mistral AI | `mistral` | ✅ | paid | `openai-chat` | 4 | | |
| mistral.rs (local) | `mistralrs` | | local | `openai-chat` | 0 | Local | Open catalog; port 1234 (same as LM Studio) |
| MLX LM server (local) | `mlx-lm` | | local | `openai-chat` | 0 | Local | Open catalog; port 8080; Apple silicon |
| ModelScope API-Inference | `modelscope` | | free | `openai-chat` | 3 | | Open catalog; free daily quota, no per-token price (costed at $0) |
| Moonshot AI (Kimi) | `moonshot` | ✅ | cheap | `anthropic-messages` | 3 | | Anthropic-compatible endpoint |
| Moonshot AI (Kimi, China) | `moonshot-cn` | | cheap | `anthropic-messages` | 2 | | Anthropic-compatible endpoint; China platform; catalog prices converted from CNY |
| Morph | `morph` | | cheap | `openai-chat` | 5 | | Fast-apply models plus hosted open models; catalog prices |
| NEAR AI Cloud | `nearai` | | paid | `openai-chat` | 3 | | Private (TEE) inference; catalog prices |
| Nebius Token Factory | `nebius` | ✅ | paid | `openai-chat` | 8 | | Open catalog |
| Novita AI | `novita` | | cheap | `openai-chat` | 3 | | Open catalog |
| NVIDIA NIM (API Catalog) | `nvidia` | ✅ | free | `openai-chat` | 3 | Yes (`hub/free`) | Open catalog; free trial endpoints, no per-token price |
| Ollama (local) | `ollama` | ✅ | local | `openai-chat` | 4 | Local | Open catalog: any pulled model tag; no key |
| Ollama Cloud | `ollama-cloud` | | paid | `openai-chat` | 4 | | Open catalog; ollama.com API key; catalog prices |
| OpenAI | `openai` | ✅ | paid | `openai-chat` | 4 | | |
| OpenCode Console | `opencode` | | paid | `openai-chat` | 5 | | Open catalog; free models are OpenCode-only and not listed |
| OpenRouter | `openrouter` | ✅ | paid | `openai-chat` | 12 | Yes (`hub/free`) | Open catalog: any `vendor/model` slug |
| Oracle OCI Generative AI | `oci` | | paid | `openai-chat` | 4 | | us-chicago-1 (override base URL for other regions); catalog prices |
| OVHcloud AI Endpoints | `ovhcloud` | | cheap | `openai-chat` | 3 | | EU; case-sensitive model ids |
| Parasail | `parasail` | | cheap | `openai-chat` | 5 | | Open catalog; `-fast` variants cost more |
| Phala Confidential AI | `phala` | | paid | `openai-chat` | 3 | | Confidential (TEE) inference; catalog prices |
| Poe API | `poe` | | paid | `openai-chat` | 3 | | Open catalog; billed in points; catalog prices |
| poolside | `poolside` | | paid | `openai-chat` | 3 | | Laguna coding models; prices unpublished (costed at $0) |
| Prime Intellect Inference | `prime-intellect` | | paid | `openai-chat` | 3 | | Open catalog; catalog prices |
| Qiniu AI Token API | `qiniu` | | cheap | `openai-chat` | 3 | | China; catalog prices converted from CNY |
| RamaLama (local) | `ramalama` | | local | `openai-chat` | 0 | Local | Open catalog; port 8080 (first free port in 8080-8180) |
| Reflection AI | `reflection` | | paid | `openai-chat` | 1 | | Prices unpublished (costed at $0) |
| Regolo.ai | `regolo` | | cheap | `openai-chat` | 3 | | EU (Italy); catalog prices |
| Requesty | `requesty` | | paid | `openai-chat` | 2 | Yes (`hub/free`) | Open catalog; 5% top-up fee not included |
| Sakana AI | `sakana` | | paid | `openai-chat` | 3 | | Fugu models; catalog prices |
| SambaNova Cloud | `sambanova` | | free | `openai-chat` | 4 | Yes (`hub/free`) | Preview models; prices unpublished in docs (costed at $0) |
| Sarvam AI Token Factory | `sarvam` | | cheap | `openai-chat` | 3 | | India; `path` override (`/v2/chat/completions`); catalog prices converted from INR |
| Scaleway Generative APIs | `scaleway` | | cheap | `openai-chat` | 3 | Trial credit | EU; prices are EUR stored as-is |
| SenseNova (SenseTime) | `sensenova` | | cheap | `openai-chat` | 2 | | China; catalog prices |
| SGLang (local) | `sglang` | | local | `openai-chat` | 0 | Local | Open catalog; port 30000 |
| SiliconFlow | `siliconflow` | ✅ | paid | `openai-chat` | 4 | | Open catalog (international site) |
| SiliconFlow (China) | `siliconflow-cn` | | cheap | `openai-chat` | 4 | | China site; catalog prices converted from CNY |
| Snowflake Cortex | `snowflake-cortex` | | paid | `openai-chat` | 3 | | Set `--base-url` with your account; PAT key; catalog prices |
| STACKIT AI Model Serving | `stackit` | | cheap | `openai-chat` | 4 | | EU (Germany); catalog prices |
| StepFun | `stepfun` | | cheap | `openai-chat` | 1 | | International platform |
| Synthetic | `synthetic` | | paid | `openai-chat` | 3 | | Open catalog; `hf:` model ids; catalog prices |
| TabbyAPI (local) | `tabbyapi` | | local | `openai-chat` | 0 | Local | Open catalog; port 5000; key on by default |
| Tencent Cloud TokenHub (Hunyuan) | `tencent-tokenhub` | | cheap | `openai-chat` | 2 | | Hunyuan (Hy) models; catalog prices |
| Tenstorrent Cloud | `tenstorrent` | | cheap | `openai-chat` | 4 | | Open catalog; catalog prices |
| text-generation-webui (local) | `textgen-webui` | | local | `openai-chat` | 0 | Local | Open catalog; port 5000 |
| Thinking Machines Tinker | `tinker` | | paid | `anthropic-messages` | 2 | | Anthropic-compatible endpoint; fine-tuned checkpoints; catalog prices |
| Tinfoil | `tinfoil` | | paid | `openai-chat` | 4 | | Confidential inference (no attestation through this API); catalog prices |
| Together AI | `together` | ✅ | paid | `openai-chat` | 6 | | Open catalog |
| Upstage (Solar) | `upstage` | | cheap | `openai-chat` | 2 | | Prices exclude VAT |
| Venice.ai | `venice` | | paid | `openai-chat` | 5 | | Open catalog |
| Vercel AI Gateway | `vercel` | | paid | `openai-chat` | 2 | Trial credit | Open catalog; provider list prices, no markup |
| vLLM (local) | `vllm` | | local | `openai-chat` | 0 | Local | Open catalog; key only if started with `--api-key` |
| Volcano Engine Ark (China) | `volcengine` | | cheap | `openai-chat` | 3 | | China; `path` override (`/api/v3/chat/completions`); catalog prices converted from CNY |
| Vultr Serverless Inference | `vultr` | | cheap | `openai-chat` | 4 | | Open catalog; catalog prices |
| W&B Inference (CoreWeave) | `wandb` | | cheap | `openai-chat` | 4 | | Open catalog; W&B API key; catalog prices |
| WRITER (Palmyra) | `writer` | | paid | `openai-chat` | 1 | | `path` override (`/v1/chat`); OpenAI-shaped chat API |
| xAI (Grok) | `xai` | ✅ | paid | `openai-chat` | 3 | | Prices double for prompts ≥200K tokens |
| Xiaomi MiMo | `xiaomi` | | cheap | `openai-chat` | 2 | | MiMo models; catalog prices |
| Xinference (local) | `xinference` | | local | `openai-chat` | 0 | Local | Open catalog; port 9997 |
| Z.ai (GLM) | `zai` | ✅ | cheap | `anthropic-messages` | 4 | | Anthropic-compatible endpoint |
| Zhipu BigModel (GLM, China) | `zhipu` | | cheap | `openai-chat` | 3 | | China platform; `path` override; CNY prices converted at 7.0/USD |

Adding a provider that speaks an existing wire format is a TOML file plus one line of Rust in the
built-in list. See [docs/adding-a-provider.md](docs/adding-a-provider.md).

## Configuration

`config.toml` is created on first run with a fresh local key and the built-in profiles.

| OS | Config (`config.toml`, `providers/`) | Data (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | same |
| Windows | `%APPDATA%\9aihub\` | same |

| Variable | Effect |
|---|---|
| `NINEAIHUB_HOME` | Put everything (config, providers, database, secrets file) in this one directory |
| `NINEAIHUB_SECRETS=file` | Store API keys in a `0600` `secrets.json` instead of the OS keychain (headless servers, CI) |
| `NINEAIHUB_CATALOG_AUTO_UPDATE=0` | Turn off the daily signed catalog check (overrides `[catalog] auto_update`) |

```toml
host = "127.0.0.1"
port = 31391
api_key = "sk-hub-…"          # generated proxy key; clients send it as Bearer / x-api-key on /v1
admin_token = "sk-hub-admin-…" # generated; desktop app and CLI only, for /api (never put it in a tool)
retention_days = 30

[router]
default_profile = "balanced"

# Rewrite client model names before routing. Longest matching glob wins.
[router.model_map]
"claude-*" = "hub/balanced"
"gpt-*"    = "hub/cheap"

[[router.profiles]]
id = "work"
description = "Sonnet first, DeepSeek as a capped fallback"

  [[router.profiles.tiers]]
  name = "primary"
  targets = ["anthropic/claude-sonnet-5-5", "openrouter/anthropic/claude-sonnet-5.5"]

  [[router.profiles.tiers]]
  name = "cheap"
  targets = ["deepseek/deepseek-flash"]
  daily_budget_usd = 2.0

[squeeze]
enabled = true
min_chars = 400
max_chars = 24000
exempt_tools = []
```

The `profiles` list replaces the built-ins, so keep the generated `best`/`balanced`/`cheap` entries
if you still want them. Full reference: [docs/configuration.md](docs/configuration.md).

## Privacy & security

- **Local only.** The router binds to `127.0.0.1` and only answers to `Host` names that point at
  this machine (DNS-rebinding defence).
- **Two secrets.** AI tools get the proxy key (`sk-hub-…`), which only works on `/v1/*`. The admin
  API (`/api/*`: accounts, settings, client configs) needs a separate admin token
  (`sk-hub-admin-…`) that is never written into tool configs, and it only answers loopback requests
  without `Forwarded`/`X-Forwarded-For` headers, so it is unreachable through tunnels. A leaked tool
  config cannot be used to read or redirect your provider keys.
- **Keys stay bound to their endpoint.** Changing an account's base URL to another host requires
  re-entering its API key.
- **Keys in your OS keychain** (macOS Keychain, Windows Credential Manager, Secret Service on Linux).
  If no keychain is available, keys go to a `0600` file and 9AIHub warns you. The backend chosen on
  first use is remembered, so keys do not "disappear" when keychain availability changes. Keys never
  go into SQLite or logs.
- **Secrets are masked before they leave.** The [Secret Shield](docs/secret-shield.md) replaces
  API keys, tokens, private keys, `.env` secrets and every provider key stored in the hub with
  placeholders before a request goes to any provider, and restores them only in the answer to your
  local tool (mask + restore by default, `[shield] mode`). The mapping lives in memory for one
  request; logs and the dashboard see counts and types only. Thinking blocks are not scanned.
- **Runaway agents are stopped.** The [Runaway Guard](docs/runaway-guard.md) warns, then blocks an
  agent session that loops or overspends, in memory and from hashes only.
- **Metadata-only logs.** The ledger stores model, tokens, cost, latency, status and route reason,
  not your prompts or completions. Upstream error text is capped at 300 characters and anything that
  looks like a key is redacted.
- **Read-only sharing is opt-in.** The viewer token (`sk-hub-view-…`) only reads redacted
  metadata on `/view/api/*`, works on this computer and the LAN only, is rate-limited and is revoked
  with `9aihub share --revoke`.
- **Public access is opt-in and never anonymous.** On the public host name, the dashboard needs an
  account (sessions in `Secure; HttpOnly; SameSite=Strict` cookies, CSRF tokens, a sign-in rate limit
  and lockout) and `/v1/*` needs a hub key. The admin token is refused there, and the owner's
  proxy key is accepted only if you opt in.
- **Chat stays on your machine.** The desktop Chat screen keeps conversations in the app's local
  IndexedDB only. They are sent to the provider you chat with and are never written to the hub's
  logs or shared through the viewer link. Delete a conversation and it is gone.
- **No telemetry.** 9AIHub talks to the providers you configure and nothing else: no analytics,
  no crash reporting. The one exception is the opt-out [model catalog](docs/catalog.md) check: once
  a day, an anonymous `GET` of a public, signed file on GitHub (no identifiers, only
  `User-Agent: 9aihub/<version>`). Turn it off with `[catalog] auto_update = false`.

Found a vulnerability? See [SECURITY.md](SECURITY.md).

## Subscriptions & Terms of Service

9AIHub **never reads, stores, or proxies subscription OAuth tokens** (Claude Pro/Max, ChatGPT Plus,
and similar). It works with **official API keys** from each provider.

Consumer subscriptions are licensed for the vendor's own apps. Anthropic, for example, does not allow
third-party tools to route requests through Free, Pro or Max plan credentials or to intermediate
Claude.ai session tokens. See Anthropic's
[Claude Code legal and compliance page](https://code.claude.com/docs/en/legal-and-compliance).
Passing your subscription token through a proxy would put your account at risk, so we don't build it.

### CLI Bridge (experimental, opt-in)

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

The *CLI Bridge* runs **your own installed, unmodified official CLI** (Claude Code `claude -p`,
`codex exec`, Gemini CLI), which signs in through the vendor's own flow. 9AIHub only starts the CLI
as a subprocess, in an empty temporary folder with the CLI's own tools off or restricted. It never
reads the CLI's credential files.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

Honest limitations: text only (requests with client tools skip the bridge by default), a few
seconds of start-up per request, each CLI adds its own system prompt, local requests only, two
concurrent runs per CLI by default, and cost shows as $0 "subscription". **It runs your official
CLI; you are responsible for your vendor's terms, and it is meant for personal, interactive-rate
use.** Details: [docs/cli-bridge.md](docs/cli-bridge.md).

## Roadmap

**Next**
- **Context-overflow auto-reroute** to a larger-context model

- **Signed desktop builds** (macOS notarization, Windows code signing), then a Homebrew cask for the desktop app

Out of scope: web-scraped "free" providers, MITM interception, reusing subscription tokens, image/audio endpoints.

## FAQ

### Is 9AIHub free and open source?

Yes. The code is MIT-licensed and lives on GitHub. 9AIHub itself costs nothing: you pay providers
directly for what you use with your own API keys, or you use free tiers (Cohere, NVIDIA NIM) and
local models through Ollama.

### Does it send my prompts anywhere besides the provider I choose?

No. There is no 9AIHub server in the middle. The router runs on your machine, binds to `127.0.0.1`
and sends each request straight to the provider your profile picks. There is no telemetry, and the
ledger stores metadata only, never prompts or completions. A prompt sent to a cloud provider does
leave your machine, because that provider has to read it, but API keys and tokens in it are masked
first by the [Secret Shield](docs/secret-shield.md). Route to Ollama if you want it to stay local.
See [Privacy & security](#privacy--security).

### Which tools work?

Claude Code, Codex CLI, OpenCode, Qwen Code and Factory Droid connect automatically. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose and Aider take a few manual steps that 9AIHub prints
for you. Anything else that speaks OpenAI Chat Completions, the OpenAI Responses API or Anthropic
Messages works too. Cursor does not, because it calls custom endpoints from its own servers.
See [Supported tools](#supported-tools).

### Can I use my Claude or ChatGPT subscription?

Not through its tokens. 9AIHub works with official API keys and never reads, stores or proxies
subscription OAuth tokens. The experimental, opt-in [CLI Bridge](#cli-bridge-experimental-opt-in)
drives your own installed official CLI instead (on `main`, coming in the next release). Otherwise use
API keys, free tiers or local models. See
[Subscriptions & Terms of Service](#subscriptions--terms-of-service).

### Can my team share one hub?

Yes, on `main` (next release). Run it on a VPS in [server mode](#run-it-for-your-team-vps--docker):
the admin adds the API keys the company pays for and gives each person an account and a hub key with
its own token, USD, rate and model limits, with an audit log. Share API keys this way, not consumer
subscriptions: Claude Pro/Max, ChatGPT Plus and similar plans are per person, so the CLI Bridge is
off in server mode.

### Why Rust?

A router sits in front of every request you make all day, so it should be small, predictable and
safe. Rust gives us one ~15 MB native binary that idles at about 26 MB of RAM, needs no Node or
Docker runtime, and forbids `unsafe` code in every crate. The same core runs inside the desktop app.

### How is this different from calling providers directly?

You get one endpoint and one local key for every tool instead of a config per tool and provider.
On top of that: fallback across tiers, providers and keys before the first byte is streamed, Squeeze
to trim noisy tool output, a savings ledger with cost per request, daily budgets per tier, and a
route reason for every request.

### Can I run it fully local?

Yes. Ollama is a built-in provider that needs no key, and the `hub/balanced` and `hub/cheap`
profiles already end with a `local` tier. Make a profile that targets only Ollama and no request
leaves your machine.

### Are the desktop builds signed?

Not yet. Your OS will warn you the first time you open them; follow
[Opening the unsigned desktop app](#opening-the-unsigned-desktop-app), check the SHA-256 sum, or use
the CLI and the browser dashboard instead.

## Contributing

The fastest way to help: **add a provider or fix a model price. That's a TOML pull request.**
Start with [docs/adding-a-provider.md](docs/adding-a-provider.md) and [CONTRIBUTING.md](CONTRIBUTING.md).

Docs: [Getting started](docs/getting-started.md) · [Configuration](docs/configuration.md) ·
[Profiles & routing](docs/profiles-and-routing.md) · [Squeeze](docs/squeeze.md) ·
[Clients](docs/clients.md) · [Desktop app](docs/desktop.md) · [Remote dashboard](docs/remote-dashboard.md) ·
[Architecture](docs/architecture.md) · [Admin API](docs/admin-api.md) · [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE). See [NOTICE](NOTICE) for third-party licenses.
