# ADR-009: CLI Bridge for subscriptions (experimental, opt-in)

**Status:** Accepted · **Date:** 2026-12-21 · **Feature:** v0.2-cli-bridge
**Author:** 10x-Team (Architect + Security + Staff Engineer)

> Numbering: ADR-008 is taken by the remote-access work on another branch.

## Context
Many users already pay for Claude Pro/Max, ChatGPT Plus/Pro or a Google AI plan, and want 9AIHub
to use those plans before it spends API credit. Spec §3 lists the CLI Bridge for v0.2 and §9.1
records the constraint: 9AIHub must never read, store, refresh or proxy subscription credentials.

The vendors ship official CLIs that sign in with their own flow and have a headless mode with
machine-readable output:
- Claude Code: `claude -p --output-format stream-json --verbose`.
- Codex CLI: `codex exec --json`.
- Gemini CLI: `gemini -p … --output-format stream-json`.

These CLIs are agents, not raw model APIs. They have their own system prompt and their own tools
(shell, file edits, web fetch), and their usage plans are sized for a person typing.

## Decision
1. **New provider kind `cli-bridge`.** Registry files may set `kind = "cli-bridge"` with a
   `[bridge]` table (`vendor`, `command`, `login`, `terms_url`). Three built-ins ship:
   `claude-cli`, `codex-cli` and `gemini-cli` (tier `subscription`, every model priced at 0).
   Each one is **disabled until the user enables it** (`9aihub bridge enable <id>`, the desktop
   toggle, or `[bridges.<id>] enabled = true`). An enabled bridge appears to the router as one
   synthetic account. Nothing is written to the account table or the keychain.
2. **Spawn only, never touch credentials.** For each request the hub runs the user's installed,
   unmodified CLI as a subprocess:
   - The prompt goes on stdin.
   - The child inherits the hub's environment, so the CLI finds its own login.
   - The hub never opens `~/.claude/.credentials.json`, `~/.codex/auth.json`,
     `~/.gemini/oauth_creds.json` or any keychain entry, and has no code that knows their
     locations. A test runs the bridge under a fake `HOME` holding decoy credential files and
     checks that their access times are unchanged and that their contents never appear in the
     request, the response or the ledger.
3. **Prompt translation.** The IR request is flattened into one prompt: the system text, then a
   labelled transcript (`[User]` / `[Assistant]`), then a short closing instruction. Images are
   not sent (the router already skips bridge models for vision requests). Client tools are
   **never** passed to the CLI.
4. **CLI tools locked down as far as each CLI allows:**
   - Claude: `--tools ""`, `--disallowedTools "*"` (also removes MCP tools), `--strict-mcp-config`
     with no MCP config, `--permission-mode dontAsk` and `--no-session-persistence`.
   - Codex: `--sandbox read-only`, `--ephemeral` and `--skip-git-repo-check`.
   - Gemini: `--approval-mode default`. In headless mode, tools that need approval (writes,
     shell) are denied.
   - Every run starts in a fresh, empty temporary working directory that is deleted afterwards.
5. **Streaming translation.** Each vendor's JSONL events are parsed into IR stream events:
   - text deltas;
   - final usage, when the CLI reports it;
   - a stop event or an error.

   Error mapping:
   - Sign-in failures map to `Credential`, with the hint "run `<cli> login` in a terminal".
   - Usage-limit and rate-limit messages map to `RateLimit`, so the normal cooldown and the
     fallback to the next candidate or tier apply.
   - Anything else maps to `Transient`.
6. **Process hygiene.**
   - Concurrency: each bridge has a semaphore (default 2). A request that finds it full falls
     through to the next candidate immediately instead of queueing.
   - Timeout: each run has an overall timeout (default 300 s).
   - On Unix the child starts in its own process group. On timeout, client disconnect or
     shutdown the whole group gets SIGKILL and the child is reaped, so no zombies are left.
   - On Windows, `kill_on_drop` and `Child::kill` end the direct child.
7. **Requests that carry client tools.** Config `bridges.<id>.tools` decides:
   - `skip` (default): the bridge is skipped and routing falls through to the next candidate. The
     route reason says why (`skipped: request has client tools`).
   - `ignore`: the bridge answers in plain text without the tools. Earlier tool calls and results
     are flattened into the transcript as text.

   `skip` is the default because agent clients (Claude Code, Codex, Cline) depend on tool calls.
   A text-only answer would quietly break their loop, while a fallback keeps it working.
8. **Billing.** Bridge requests cost $0, and the ledger row carries `billing = "subscription"`,
   which the UI shows as "subscription".
9. **Local only.** Bridges are skipped for any request that does not come straight from this
   computer: a non-loopback peer, or any `Forwarded`/`X-Forwarded-*`/`X-Real-IP` header. This
   covers tunnels and public hosts.
   - TODO(remote-accounts): when hub-issued user keys land, also refuse bridges for any key other
     than the local owner's. Today `/v1/*` has a single local proxy key, so the origin check is
     the whole rule.
10. **`hub/subscription` profile.** A new built-in profile tries the three bridges first, then the
    `balanced` tiers. Existing profiles are unchanged. Users can also put `claude-cli/default`
    (or `claude-cli/sonnet`, …) at the top of any custom profile.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| **OAuth/token passthrough** (read the CLI's token, call the vendor API directly, or let a client's bearer token transit the hub) | Real API semantics, tools work, faster | Anthropic's Claude Code terms forbid third parties from routing requests through Free/Pro/Max credentials or from collecting, storing or intermediating Claude.ai credentials and session tokens. OpenAI's and Google's terms similarly limit consumer credentials to their own apps. Refreshing tokens also means writing the vendor's credential store. | Breaks vendor terms and exposes users' accounts. A token held by 9AIHub would be the highest-value secret on the machine. Rejected outright (spec §9.1). |
| Scrape the vendors' web apps | Works without a CLI | Clearly against the terms; brittle; MITM-style | Out of scope (spec §3) |
| Long-running CLI sessions (`--input-format stream-json`) reused across requests | Lower start-up latency | Conversation state leaks between requests and clients; harder cleanup | Isolation matters more than about 1 s of start-up |
| Pass client tools to the CLI as MCP servers | Tools could work | The CLI would run the client's tools itself, outside the client; huge prompt-injection surface | Unsafe and not faithful |
| Queue requests when the semaphore is full | No fallback needed | A CLI turn can last minutes; queued agents time out | Falling through matches router semantics |

## Consequences
- Positive:
  - Users can spend a subscription they already pay for, with fallback to API keys when its
    limit is hit.
  - No credential ever touches 9AIHub.
- Negative:
  - Bridge answers are text-only and slower: about 1–3 s of CLI start-up per request.
  - Cache and token accounting is whatever the CLI reports, and is sometimes missing.
  - Each CLI also applies its own system prompt, so outputs differ from the raw API.
- Neutral: three new vendor stream formats to maintain. Fixtures are recorded from the documented
  schemas and source.

## Risks
- **Vendor terms for automated use.** The CLIs are licensed for personal use by the signed-in
  user, and plans are sized for interactive use. Running many automated or parallel jobs through
  them may breach the plan's usage policy and get the account limited.
  - Mitigations: the bridges are off by default and local-only, with a low concurrency cap
    (default 2).
  - Every UI and doc surface says plainly: "this runs your official CLI; you are responsible for
    your vendor's terms; for personal, interactive-rate use".
- **Prompt injection through the CLI's own tools.** The prompt can contain text controlled by the
  client, from files or web pages, so a CLI with tools could be steered into reading or changing
  files.
  - Mitigations: tools are disabled or denied, Codex runs in the read-only sandbox, every run
    starts in an empty temporary directory, no MCP servers are loaded for Claude, and sessions
    are not persisted.
  - Residual risk: Codex's read-only sandbox still allows reads outside the working directory,
    and Gemini's read-only tools stay available. This is documented.
- **Concurrency and rate limits.** Vendor limits are opaque. Limit messages map to `RateLimit`
  with exponential cooldown. The per-bridge semaphore stops bursts from fanning out.
- **Process cleanup.**
  - CLIs spawn helpers (node, MCP servers, sandboxes). Unix kills the process group and reaps
    the child; tests cover the timeout and client-disconnect paths, including a grandchild.
  - On Windows grandchildren can outlive a kill, because the hub doesn't use Job objects yet.
    This is documented as a gap.
- **Flag and format drift.** The CLIs change quickly, so flags and event schemas are pinned in
  code comments with their sources. Unknown event types are ignored, and a missing terminal
  event becomes a `Transient` error that falls back.
