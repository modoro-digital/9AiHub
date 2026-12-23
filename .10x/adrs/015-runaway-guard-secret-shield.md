# ADR-015: Runaway Guard and Secret Shield

**Status:** Accepted · **Date:** 2026-12-23 · **Feature:** guard-shield
**Author:** 10x-Team (Architect + Security + SDE + QA)
**Builds on:** ADR-005 (secrets, privacy), ADR-008 (hub keys, limits, wire-format errors, audit),
ADR-010 (server mode), ADR-014 (session key, route-reason notes, IR stream filters)

## Context
Two failure modes cost users money or leak data, and both pass through the hub on every request:

1. **Runaway agents.** Coding agents (Claude Code, Codex, Cline, …) sometimes loop: the same tool
   call with the same arguments gets the same result again and again, or the model repeats the same
   text, or a session simply burns tokens far beyond normal. Nothing stops it today except per-key
   daily limits (ADR-008), which only exist on hub keys and trip hours too late.
2. **Secrets in prompts.** Agents read `.env` files, shell history and config into tool results, and
   that text goes to the upstream provider. The provider (and its logs, abuse monitoring, or
   training pipeline where allowed) then holds the user's cloud keys.

Both must cost almost nothing per request (in memory, no disk writes, no prompt text stored).

## Decision

### 1. Runaway Guard (`hub-server/src/guard.rs`)
**Session.** The ADR-014 session key (`session.rs`: caller scope + requested model + Claude Code /
Codex / `prompt_cache_key` / fingerprint) identifies a session. It is now derived whenever the guard
*or* stickiness is on. Only the 128-bit hex digest is kept.

**Signals** (checked in this order, before key limits and routing):
| Signal | Rule | Default |
|---|---|---|
| Repetition | The last `repeat_turns` assistant turns in the request history are identical. A turn's signature is a hash of its tool calls (name + canonical JSON args) **and** the tool results that answer them, or of its text when it has no tool call. Turns without content are ignored. | `repeat_turns = 6` |
| Velocity | Requests in the session's last 60 s exceed `max_rpm`. | `max_rpm = 120` |
| Token cap | input + cache read/write + output tokens used by the session since it started (or was resumed) exceed `session_tokens`. | `50_000_000` |
| USD cap | cost of the session exceeds `session_usd`. | `20.0` |

The history scan is stateless and bounded (it stops at the first differing turn, at most
`repeat_turns` turns), so a restart does not hide a loop. Hashes use std `SipHash` in memory only.

**Escalation** (`mode = "block"`, default): the first triggered request is forwarded with a
**warning** (route-reason note `guard: warn — <reason>`, header `x-9aihub-guard: warn`, `guard`
dashboard event). Each further triggered request is a *strike*; at `block_after = 3` strikes the
session is **blocked** for `cooldown_secs = 600`. A request that does not trigger resets the strikes
(the loop broke). `mode = "warn"` never blocks; `mode = "off"` skips everything.

**Block response** in the client's own wire format (OpenAI Chat, Responses, Anthropic, Gemini), with
the message `9AIHub Runaway Guard stopped this session: <reason>. Resume in the dashboard or wait
<cooldown>.`, a distinctive type `runaway_guard_error` (OpenAI `code: runaway_guard_blocked`, Gemini
`ErrorInfo.reason: RUNAWAY_GUARD`), and headers `x-9aihub-guard: block`, `x-should-retry: false`,
`Retry-After: <remaining s>`. Blocked requests never reach an upstream and cost nothing.

**Status code.** What the clients do (sources below):
| Client | 429 | 400 |
|---|---|---|
| Anthropic SDKs, OpenAI SDKs (Stainless) | retried (408/409/429/5xx), **unless** `x-should-retry: false` | not retried |
| Claude Code (`withRetry`) | retried up to 10× (`CLAUDE_CODE_MAX_RETRIES`) unless `x-should-retry: false` | not retried (except a max-tokens overflow) |
| Codex CLI | retried `request_max_retries` (4) times unless the type is a quota type; then shows only `exceeded retry limit, last status: 429` | `unexpected status 400: <body>`: stops at once and shows our message |
So `block_status = "auto"` (default) answers **429** + `x-should-retry: false` for Anthropic, OpenAI
Chat and Gemini clients (correct semantics, SDKs and Claude Code stop), and **400** for the Responses
API (Codex), which otherwise retries 429 four times and hides the message. `"429"` / `"400"` force one
code. Even when a client retries anyway, every retry is answered locally while the block lasts.

**Resume / expiry.** Blocks expire after the cooldown. `POST /api/guard/{id}/resume` (owner, audited),
the dashboard Guard panel and `9aihub guard list|resume <id>` (desktop; on a server the CLI says to use
the dashboard, as ADR-010 does for `status`) clear the block. Resume and expiry set *baselines*:
caps count from that point, the rpm window is cleared, and the repetition rule needs `repeat_turns`
**new** identical turns, so the agent's existing history does not re-trigger at once.

**Per-key overrides** reuse hub-key limits (ADR-008): `KeyLimits.session_tokens` and
`KeyLimits.session_usd` (schema v5, two nullable columns on `api_keys`) replace the global caps for
that key's sessions. `[guard.overrides]` is not added: keys are where per-person limits already live.

**State and cost.** `HashMap<session, SessionGuard>` behind one mutex: O(1) per request (the rpm
window is a deque capped at `max_rpm + 1` entries). Idle sessions are dropped after `idle_secs = 3600`;
at most `max_sessions = 10_000` (oldest dropped). Totals since start: warnings, blocks, blocked
requests, and a **saved estimate** = blocked requests × the session's average tokens and cost per
request. `GET /api/guard` returns config, active sessions (id = first 12 hex chars, key name, client,
state, reason, counts) and totals; never prompt text.

### 2. Secret Shield (`hub-server/src/shield.rs`)
**Where.** On the IR request, after Squeeze (so Squeeze output is covered) and before any encoder,
so every upstream wire format (OpenAI Chat, Anthropic, Gemini, and Responses clients) is covered by
one code path. Scanned: system text, message text, tool results (recursively), and string values
inside previous tool-call arguments. Not scanned: thinking blocks (their signatures must be echoed
unchanged; Anthropic rejects modified thinking), images, tool definitions.

**Rules** (adapted from gitleaks' default config and trufflehog detectors; `regex` crate, already a
workspace dependency):
| Type | Pattern (summary) |
|---|---|
| `anthropic_key` | `sk-ant-<kind>-` + ≥ 40 key chars |
| `openai_key` | `sk-proj-`/`sk-svcacct-`/`sk-admin-` + ≥ 40, or legacy `sk-` 20 + `T3BlbkFJ` + 20 |
| `api_key` | generic `sk-` + ≥ 32 alphanumerics (DeepSeek-style and older OpenAI keys) |
| `hub_key` | `sk-hub-…` (owner proxy, admin, viewer, hub-issued keys) |
| `google_api_key` | `AIza` + 35 |
| `aws_access_key_id` | `AKIA`/`ASIA`/`ABIA`/`ACCA`/`A3T?` + 16 base32 (skips `…EXAMPLE`) |
| `aws_secret_key` | 40 base64 chars after an `aws_secret_access_key` / `secret_access_key` style name |
| `github_token` | `ghp_`/`gho_`/`ghu_`/`ghs_`/`ghr_` + ≥ 36, `github_pat_` + ≥ 60 |
| `slack_token` | `xox[abposr]-` + ≥ 10 with ≥ 6 digits |
| `stripe_key` | `sk_live_`/`rk_live_`/`sk_test_`/`rk_test_` + ≥ 10 |
| `private_key` | `-----BEGIN … PRIVATE KEY-----` … `-----END … PRIVATE KEY-----` |
| `jwt` | `eyJ…​.eyJ…​.<sig>` (three base64url parts) |
| `env_secret` | a whole `.env`-style line `NAME=value` whose name contains password/secret/token/key/… and whose value is 8–512 chars, has entropy ≥ 3.0 bits/char (or ≥ 2.5 with 3 character classes and ≥ 12 chars), and is not a reference or placeholder (`${…}`, `<…>`, calls, attribute paths, `changeme`, `example`, `your…`, `xxxx`) |
| `stored_secret` | exact match of any provider key in the hub's secret store (≥ 8 chars), and the hub's own proxy/admin/viewer tokens |
Every match must end at a token boundary (no key character right after it). Overlapping matches keep
the earliest, then the longest. `[shield] allowlist` regexes exempt matching values. Tests cover
negatives: UUIDs, git SHAs, SHA-256 hex, base64 blobs, `sk-` in prose, AWS docs example key, `.env`
references and placeholders, Python/JS code that reads env vars.

**Placeholder.** `[REDACTED:<type>:<4 hex>]`; the hex is HMAC-SHA256 of the value under a key derived
from the hub's admin token, so it is stable across requests and restarts (prompt caches keep hitting,
the model can tell two secrets apart) and reveals nothing an upstream could test guesses against. On a
4-hex collision inside one request the placeholder grows to 8 hex.

**Restore.** `mode = "mask_restore"` (default): the placeholder → value map lives only in the request
context (every request re-masks the full history, so no session map is needed) and is dropped when the
request ends; never logged or written to disk. Placeholders in the answer's text and in tool-call
arguments are replaced with the original value (JSON-escaped inside streamed `partial_json`), so an
agent that writes a `.env` file still works. Streaming: a per-block filter after tool-call recovery
holds back at most one placeholder length (64 bytes) of a delta that could be the start of
`[REDACTED:`, so placeholders split across chunks are restored; the held tail is flushed on block
stop, stream stop, and stream end. `mode = "mask"` never restores. `mode = "off"` passes through.

**Who decides.** On by default everywhere, including server mode. A client may send
`x-9aihub-shield: off` to skip it for one request (e.g. a deliberate "rotate this key" prompt);
`[shield] mandatory_for_hub_keys = true` makes hub-key requests ignore that header (the admin decides
for staff). The owner's own requests can always opt out.

**Reporting.** Route reason `shield: masked N secret(s) (types)` and `shield: restored N`; header
`x-9aihub-shield: masked=N`; in-memory counts by type since start in `GET /api/guard` (`shield`
section) and the dashboard. Never values, never placeholders' hashes.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Guard per hub key instead of per session | Simple | One looping agent blocks a person's other sessions | ADR-014 session key exists |
| Persist guard state in SQLite | Survives restarts | Writes per request | History scan is stateless; caps are a safety net |
| Block on first trigger | Saves the most | Legit polling loops (CI status) get stopped without warning | Warn, then block after strikes |
| Always 429 | Uniform | Codex hides the message after 4 retries | `auto`: 400 for Responses only |
| Inject a warning into the model's answer | Agent sees it | Alters model output; breaks tool-call semantics | Header + dashboard |
| Bundle gitleaks/trufflehog | Hundreds of rules | Go binaries, process spawn per request, false positives on code | 13 tuned rules + exact store match |
| `aho-corasick`/`RegexSet` for all rules | Faster | Need spans per rule anyway | Rules are anchored on rare prefixes; fast enough |
| Keep the placeholder map per session | Restores placeholders from earlier turns | Secrets held in memory for an hour | Every request carries the history and re-masks it |
| Mask thinking blocks | More coverage | Breaks Anthropic thinking signatures | Documented gap |

## Consequences
+ A looping agent costs at most a few extra requests, then nothing, and the user sees why.
+ Provider keys, cloud credentials and tokens stop leaving the machine in prompts, without breaking
  agents that need the values in their own tool calls.
− Repetition can flag legitimate polling; it only warns first, and the cooldown expires on its own.
− Pattern-based masking has false negatives (custom token formats) and rare false positives
  (high-entropy `.env` values that are not secrets); `allowlist` and the per-request opt-out exist.
− With `mask_restore`, a prompt-injected model can still make the agent *use* a secret in a tool
  call (e.g. `curl …?k=[REDACTED:…]`); the shield guarantees only that the provider never receives
  the value. Use `mode = "mask"` where agents should never get secrets back.
− Streams hold back up to 64 bytes when a delta ends in something that could start a placeholder.

## Sources
- Anthropic API errors (429 `rate_limit_error`, retry guidance): https://platform.claude.com/docs/api/errors
- Anthropic Python SDK retry rules (`x-should-retry`, 408/409/429/5xx): https://deepwiki.com/anthropics/anthropic-sdk-python/4.5-request-lifecycle-and-error-handling
- Claude Code retry logic (`withRetry`: 10 retries, honours `x-should-retry: false`, 400 not retried), community mirror of the published CLI source: https://tangled.org/oppi.li/claude-code/raw/main/services/api/withRetry.ts
- Codex CLI retries (`request_max_retries = 4` for 429/5xx; quota types terminal): https://codex.danielvaughan.com/2026/04/12/codex-cli-rate-limiting-backoff-retry-quota/
- Codex error display (`unexpected status {status}: {body}` vs `exceeded retry limit, last status`), from a published fork of `codex-rs/core/src/error.rs`: https://docs.rs/agcodex-core/0.1.0/src/agcodex_core/error.rs.html
- gitleaks default rules (AWS, GitHub, Slack, Stripe, GCP, JWT, private key, OpenAI, Anthropic; entropy for generic keys): https://github.com/gitleaks/gitleaks/blob/master/config/gitleaks.toml
- trufflehog detectors (AWS secret near key id, verification-free patterns): https://github.com/trufflesecurity/trufflehog/tree/main/pkg/detectors
