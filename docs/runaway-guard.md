# Runaway Guard

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

Coding agents (Claude Code, Codex, Cline, Aider, …) sometimes get stuck: they run the same tool
call with the same arguments, get the same result and try again, or they repeat the same answer, or
a session simply burns far more tokens than any normal task. The Runaway Guard watches each agent
session and steps in: first with a warning, then by stopping the session until you resume it or a
cooldown passes. A blocked request never reaches a provider, so it costs nothing.

Design and sources: [ADR-015](../.10x/adrs/015-runaway-guard-secret-shield.md).

## What is a session

The same session key as [session stickiness](profiles-and-routing.md#session-stickiness): who is
calling (the hub key, or the owner), the requested model, and Claude Code's session id (plus its
subagent id), Codex's session id, `prompt_cache_key`, `x-session-id`, or a hash of the conversation
start. Two people, two subagents or two profiles never share a session. Only a hex digest is kept,
in memory; the dashboard shows its first 12 characters.

## Rules

| Rule | Triggers when | Default |
|---|---|---|
| Repetition | the last `repeat_turns` assistant turns in the conversation are identical: the same tool call (name + arguments) **with the same tool result**, or the same reply text answered by the same user text | 6 turns |
| Velocity | more than `max_rpm` requests in the last minute in this session | 120 |
| Token cap | the session used more than `session_tokens` tokens (input + cache reads/writes + output) | 50 M |
| USD cap | the session cost more than `session_usd` | $20 |

Repetition is read from the conversation the agent sends (it carries its own history), so a restart
of the hub does not hide a loop. A different argument, a different tool result or a new message
from you breaks the run. Tool-call ids are ignored, because agents give every call a new one.
Text that agents attach next to tool results (Claude Code's `<system-reminder>` blocks) is ignored
too.

## What happens

With the default `mode = "block"`:

1. The **first** request that trips a rule is still forwarded. The answer carries
   `x-9aihub-guard: warn`, the route reason in the request log gets
   `guard: warn — <reason>`, and the dashboard's Guard panel shows the session as *Warned*.
2. Each further request that still trips a rule is a strike. At `block_after` strikes (default 3,
   so two more looping requests after the warning) the session is **blocked** for `cooldown_secs`
   (default 10 minutes).
3. A request that trips nothing resets the strikes: the loop broke, so the warning clears.

While a session is blocked, every request gets an error in the client's own format, for example
(OpenAI Chat):

```json
{"error": {"message": "9AIHub Runaway Guard stopped this session: the same tool call with the same result repeated 8 times. Resume in the dashboard or wait 10 min.",
           "type": "runaway_guard_error", "param": null, "code": "runaway_guard_blocked"}}
```

Anthropic clients get `{"type": "error", "error": {"type": "runaway_guard_error", "message": …}}`,
Gemini-format bodies carry `status` and an `ErrorInfo` with `reason: RUNAWAY_GUARD`. Headers:
`x-9aihub-guard: block`, `x-should-retry: false`, `Retry-After: <seconds left>`.

### Why 429 for most clients and 400 for Codex

| Client | What it does with 429 | With 400 |
|---|---|---|
| Anthropic and OpenAI SDKs | retry, unless the answer says `x-should-retry: false` | no retry |
| Claude Code | retries up to 10 times, unless `x-should-retry: false` | no retry, shows the message |
| Codex CLI | retries 4 times (`request_max_retries`), then shows only `exceeded retry limit, last status: 429` | stops at once and shows our message |

So `block_status = "auto"` (default) answers **429** with `x-should-retry: false` to Anthropic,
OpenAI Chat and Gemini clients, and **400** to the Responses API, which is what Codex uses. Set
`"429"` or `"400"` to force one code. Even if a client retries anyway, every retry is answered by
the hub during the block, at no cost. Sources are listed in ADR-015.

## Resume

- Dashboard: **Overview** or **Live** → *Guard* panel → **Resume** on the session.
- CLI on the hub's machine: `9aihub guard list`, then `9aihub guard resume <id>`.
- On a server (server mode) the admin token is refused over HTTP, so use the dashboard (owner
  sign-in). `9aihub guard` says so.
- Or wait: blocks expire after `cooldown_secs`.

Resuming (or expiry) starts the session's counters again: caps count from that moment, the
one-minute window is cleared, and the repetition rule needs `repeat_turns` **new** identical turns,
so the agent's existing history does not block it again straight away. Resume is owner-only and
written to the audit log (`guard.resume`).

## Saved estimate

Each blocked request adds the session's average tokens and cost per request to "saved (est.)". It
is an estimate of what the loop would have spent, not a measurement.

## Configuration

```toml
[guard]
mode = "block"           # "off" | "warn" (never blocks) | "block" (warn first, then block)
repeat_turns = 6         # identical trailing turns that count as a loop (0 = rule off)
max_rpm = 120            # requests per minute per session (0 = rule off)
session_tokens = 50000000
session_usd = 20.0       # 0 = rule off
block_after = 3          # triggered requests before a block (1 = block at once)
cooldown_secs = 600
idle_secs = 3600         # a session idle this long is forgotten
max_sessions = 10000     # oldest unblocked sessions are dropped first
block_status = "auto"    # "auto" | "429" | "400"
```

### Per hub key

Hub keys (`sk-hub-u-…`) can have their own session caps, which replace `session_tokens` and
`session_usd` for that key's sessions. In the dashboard: **Keys** → create or edit → *Runaway Guard
per agent session*. From the CLI: `9aihub key create --name intern --session-tokens 5000000
--session-usd 5`. API: `session_tokens` / `session_usd` on `POST`/`PATCH /api/keys` (0 clears).

## API

- `GET /api/guard` (owner): `config`, warned and blocked `sessions` (id, state, reason, key name,
  client, model, requests, tokens, cost, requests in the last minute, blocked requests, saved
  estimate), `totals` since start, `tracked_sessions`, and the Secret Shield's `config` and `stats`.
- `POST /api/guard/{id}/resume` (owner): resume sessions whose id starts with `{id}` (at least 6
  characters). 404 when none is warned or blocked.
- `/api/events` sends a `guard` event on every warn, block, resume, clear and expiry.

## Cost

One mutex and a hash map lookup per request; the minute window holds at most `max_rpm + 1`
timestamps. Hashing stops at the first turn that differs, so a normal conversation hashes two turns.
Nothing is written to disk and no prompt text is kept.

## Limits

- Legitimate polling (waiting for CI with the same command and the same output) looks like a loop.
  That is why the first trigger only warns; raise `repeat_turns` or `block_after` if your agents
  poll a lot.
- An agent that changes one argument every time (a counter, a timestamp) is not caught by the
  repetition rule; the velocity and cost caps still apply.
- State is in memory: a restart forgets blocks and caps (repetition is re-detected from history).
