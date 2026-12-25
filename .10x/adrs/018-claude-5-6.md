# ADR-018: Claude Opus 5.6 / Sonnet 5.6 and append-only conversation history

**Status:** Accepted · **Date:** 2026-12-25 · **Feature:** claude-5-6
**Author:** 10x-Team (Architect + SDE + Security + QA)
**Builds on:** ADR-002 (registry), ADR-003 (profiles), ADR-014 (tool-call recovery, stickiness),
ADR-015 (Secret Shield), Squeeze (`crates/hub-squeeze`)

## Context
Anthropic released Claude Opus 5.6 and Claude Sonnet 5.6. They were not in the registry, so
`claude-opus-5-6` / `claude-sonnet-5-6` were not resolvable as direct models: a request fell
through to `hub/balanced`, whose first target is Claude Sonnet 5.5.

The 5.6 models also make the "history-editing check" (Anthropic's name: preserved thinking,
prefix check) a hard error on **every** account. 9AIHub rewrites requests (Squeeze, Secret
Shield) and answers (Secret Shield restore, tool-call recovery), so it has to be sure it never
makes a conversation look edited.

### Facts verified at primary sources (2026-12-25)
| Claim | Source | Verified value |
|---|---|---|
| Model ids | <https://platform.claude.com/docs/en/about-claude/models/overview>, <https://platform.claude.com/docs/en/models/opus-5-6/migration-guide> | `claude-opus-5-6`, `claude-sonnet-5-6`. Fixed ids, no date suffix, no separate alias. |
| Context / max output | models overview | 1M tokens context (no beta header), 128K max output, both models. |
| Prices (USD / 1M) | <https://platform.claude.com/docs/en/about-claude/pricing> | Opus 5.6: input 4, output 20, 5-min cache write 5, cache read 0.20. Sonnet 5.6: 2 / 10 / 2.50 / 0.10. Same as the 5.5 models. |
| Capabilities | models overview | text + image input, tools, streaming; thinking is adaptive and always on, default effort `medium`. |
| OpenRouter slugs | <https://openrouter.ai/anthropic> | `anthropic/claude-opus-5.6` ($4/$20), `anthropic/claude-sonnet-5.6` ($2/$10), 1M context. |
| History check | Opus 5.6 migration guide | "On Claude Opus 5.6, conversations need to be append-only. When you send a thinking block back, the API checks that the `system` prompt, `tools`, and messages before it haven't changed. By default, a request that fails this prefix check returns a 'bound to a different conversation' 400 error." "Send every thinking block back in its original position. Include empty blocks and progress updates." "Edited, reordered, or partly dropped thinking blocks return a 400 error." |
| Same on Sonnet 5.6 | <https://platform.claude.com/docs/en/models/sonnet-5-6/migration-guide> | Same 400 on a failed prefix check. Thinking blocks work only in the account that produced them (or a linked one); in another account they are dropped without an error. |
| Stopgap | Opus 5.6 migration guide | header `anthropic-beta: thinking-binding-controls-2026-08-01` + `thinking.block_binding.prefix_mismatch_behavior = "drop_block"` drops failing blocks instead of a 400 (more output tokens). |
| Where the 400 also applies | Claude API skill (`model-migration.md`) | Claude Fable 5.2: every account. Opus 5.5 / Sonnet 5.5: "might or might not" return the 400. |

What differs from the radar: the check is not about prompt-cache prefixes and not only about
signatures. It is a *conversation* check bound into each thinking block's signature: any byte
change to `system`, `tools`, or an earlier message invalidates every later thinking block. The
API compares the conversation **as sent**, so the bytes the model saw when it wrote a block must
be sent again, unchanged, on every later turn. A secret removed for privacy is still allowed
(and still costs the reasoning). Changing a tool's schema or an MCP server's tool list also
counts.

## Decision

### 1. Registry
- `providers/anthropic.toml`: add `claude-opus-5-6` and `claude-sonnet-5-6` (verified numbers
  above). Keep every 5.5 model.
- `providers/openrouter.toml`: add `anthropic/claude-opus-5.6` and `anthropic/claude-sonnet-5.6`.
  (`opencode` already lists `claude-opus-5-6`.) No Bedrock or Vertex entry: our `bedrock`
  provider is the OpenAI-compatible endpoint, which has no Claude models, and there is no Vertex
  provider.
- New optional model field `history_immutable = true` (`ModelInfo::history_immutable`, serde
  default `false`). A plain bool, not a new `Capability` variant: older binaries that read a
  newer signed catalog (ADR-013) ignore an unknown field, but would reject an unknown enum
  value. Set on Opus 5.6, Sonnet 5.6, Fable 5.2, Opus 5.5 and Sonnet 5.5 (direct and OpenRouter).
- There is no checked-in catalog snapshot: the catalog is built from `providers/*.toml` on
  `main` by CI, so these files are the only change.

### 2. Profiles
- `hub/best` tier `strong`: `anthropic/claude-opus-5-6` first, then Opus 5.5, Gemini 4 Argon,
  then the OpenRouter copies (5.6 before 5.5).
- `hub/balanced` / `hub/subscription` tier `primary`: `anthropic/claude-sonnet-5-6` first; Sonnet
  5.5 stays right after it as a fallback (same price, and a different model id so a 5.6-only
  outage still has a Claude target).
- Connect (Claude Code) maps no model ids by default: Claude Code keeps sending its own
  `claude-*` names, so `claude-opus-5-6` now resolves as a direct model. Nothing to change there.

### 3. History must be a pure function of the history (all transforms)
The hub never stores a conversation; clients resend the full history every turn. So the bytes we
send for turn *k* are `encode(transform(history_k))`. The prefix check passes iff that function
is **prefix-stable**: the output for an earlier part of the history depends only on that part,
and is the same on every turn. Rules:

- **Squeeze** is already a pure function of each tool result's text, its command, the config and
  `SQUEEZE_VERSION` (it re-squeezes every turn, not just the latest). That is the right design.
  "Squeeze only the newest turn" would be *wrong*: the newest result is squeezed on turn *k* and
  sent raw on turn *k+1*, which is exactly an edit. Kept as is; tests pin it.
- **Secret Shield** placeholders are an HMAC of (kind, value) under a key derived from the admin
  token, so the same secret gets the same placeholder in every request and after a restart.
  Thinking and redacted-thinking blocks are never masked or restored (they are signed). One gap
  was fixed: in `mask_restore` mode the model may write a placeholder, the client receives the
  real value, and resends it in the assistant turn *without* the context a pattern needs (e.g.
  `DB_PASSWORD=` in front). It used to go upstream unmasked: a leak, and an edit of what the
  model wrote. Now a value detected anywhere in a request is also masked wherever it appears
  later in the same request (processing order: system, then messages in order). This is still
  prefix-stable: a value learned at position *p* only changes text after *p*, and every earlier
  request that contained that later text also contained *p*.
- **Tool-call recovery** (ADR-014) rewrites an answer (text → tool call). The client then sends
  back a tool call the model never wrote, which is an edit of the assistant turn. It is now
  skipped for attempts whose model has `history_immutable` (these models do not need it).
- **`thinking` object:** unchanged. The translator keeps only `{type: "enabled",
  budget_tokens}` and drops any other `thinking` object (so `adaptive`, the 5.6 default, is
  implied). Passing `adaptive` objects through (for `display` or the `block_binding` stopgap)
  was considered and left out of 0.3.0: Claude Code's requests can be routed to other
  Anthropic-wire providers (MiniMax, Moonshot, Z.ai) that may reject it. Follow-up.
- The translator's own decode/encode is deterministic per message (merging same-role messages,
  `tool_result` first, empty text dropped, ids sanitised), so it is prefix-stable too. Signed
  thinking blocks (empty ones included) are re-encoded field for field.

### 4. What we do not do
- No per-target "skip Squeeze / Shield": both run once, before routing, on the IR, and making
  them differ per target would mean a different history for the same conversation whenever a
  fallback changes the target. Secret Shield must never be skipped for privacy reasons anyway.
- No `drop_block` injected by the hub: it hides bugs and raises cost.

## Consequences
- Requests for `claude-opus-5-6` / `claude-sonnet-5-6` route to those models; `hub/best` and
  `hub/balanced` prefer them.
- Changing Squeeze or Shield config (or upgrading to a build with another `SQUEEZE_VERSION`) in
  the middle of a conversation still changes earlier turns once: on these models that is a 400
  for that conversation (start a new one). Documented.
- Known limits, unchanged by this ADR: server-tool and `fallback` blocks are not representable in
  the IR and are dropped from answers and requests; a conversation spread over Anthropic keys of
  different organizations loses its thinking blocks (dropped, no error) — session stickiness
  (ADR-014, on by default) keeps a conversation on one account; a request with
  `thinking.type = "enabled"` + `budget_tokens` is still sent as such and the 5.x models answer
  400 (pre-existing for Opus/Sonnet 5.5 and Fable 5.2; tracked separately).
- Tests (wiremock only, no real API call): a multi-turn conversation with Squeeze and Shield on
  sends byte-identical earlier turns to an Opus 5.6 target; signed (and empty) thinking blocks
  pass through untouched; routing picks Opus 5.6 for its id and for `hub/best`, Sonnet 5.6 for
  `hub/balanced`; recovery is off for Opus 5.6.
