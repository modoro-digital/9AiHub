# SDE: CLI Bridge + budget reservations (2026-12-21)

## ADR-009: CLI Bridge (experimental, opt-in)
- New crate `hub-bridge`: vendor flags (`Vendor::args`), prompt flattening (`prompt.rs`), PATH detection (`detect.rs`, `NINEAIHUB_BRIDGE_PATH`), per-vendor JSONL parsers to IR events (`parse.rs`), process runner (`run.rs`).
- Registry: `ProviderKind::{Http, CliBridge}` and a `[bridge]` table. Built-ins `claude-cli`, `codex-cli`, `gemini-cli` (tier `subscription`, zero prices, auth none). Validation rejects bridges with a base_url, auth or prices.
- Hard rule: never read, copy, store, refresh or proxy vendor credentials. The CLI gets the user's normal HOME/env and signs in itself. Enforced by `hub-server/tests/bridge_credentials.rs` (fake HOME, canary decoys, atime and output checks).
- Process: empty tempdir cwd, `process_group(0)` + `kill_on_drop`, `killpg(SIGKILL)` on timeout / client disconnect / after the terminal event (3 s grace), always reaped. Stderr capped at 16 KiB.
- Flags verified from docs/source (URLs in `hub-bridge/src/lib.rs` and provider TOMLs):
  - Claude: `-p --output-format stream-json --verbose --include-partial-messages --tools "" --disallowedTools "*" --strict-mcp-config --permission-mode dontAsk --no-session-persistence`. Not `--bare` (it ignores the claude.ai login).
  - Codex: `exec --json --sandbox read-only --skip-git-repo-check --ephemeral --color never -`.
  - Gemini: `--output-format stream-json --approval-mode default --prompt <suffix>`, prompt on stdin.
- Errors: auth → Credential + "(run `<login>` in a terminal)". Limit/quota → RateLimit. Other → Transient. Limit phrases are checked before auth phrases.
- Server:
  - Bridges are synthetic accounts `bridge:<id>` (health and cooldowns reuse router machinery).
  - Semaphore per bridge (`try_acquire`, busy = skip with no cooldown).
  - Tools policy skip/ignore.
  - Local-only via a `RequestOrigin` extension (loopback peer, no proxy headers) and a router skip.
  - `billing = "subscription"` column (migration v3). Cost $0.
- Admin API `/api/bridges` (GET, PATCH, POST test). `command` is config-file only.
- CLI `9aihub bridge list|enable|disable|test`.
- Desktop: Providers → Subscriptions (experimental). Live shows a Subscription badge.
- Profile `hub/subscription` added. Defaults unchanged (`balanced`).

## Budget reservation (tech debt from MVP)
- Budgets are per profile tier (not per account), so reservations are per tier.
- `Router::estimate_cost` = input tokens + min(max_tokens, 1024) output at target prices.
- `Router::reserve` checks `spent + reserved < budget` under the existing spend mutex, returns a `BudgetReservation` that settles to the actual cost or releases on Drop.
- Test: 20 parallel requests against a $0.10 tier end within one request of the cap (fails with the reservation disabled).

## Gaps
- Windows: no Job Object, so CLI grandchildren survive a kill. Process tests are unix-only.
- Codex read-only sandbox and Gemini read-only tools can still read files outside the temp dir.
- Fixtures are built from documented schemas, not recorded from real CLIs. Never run against real CLIs.
- Newer flags (`--tools`, `dontAsk`, `--no-session-persistence`, `--ephemeral`) need recent CLI versions.
- Remote accounts branch must also refuse bridges for hub-issued user keys (TODO(remote-accounts) in `auth.rs` and the router).
- An attempt's output can exceed its 1024-token allowance, so overshoot is bounded, not zero.
