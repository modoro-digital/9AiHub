# ADR-014: Routing reliability — session stickiness, tool-call recovery, empty-reply failover, server-mode `hub/free`

**Status:** Accepted · **Date:** 2026-12-23 · **Feature:** routing-reliability
**Author:** 10x-Team (Architect + SDE + Security + QA)
**Builds on:** ADR-003 (profiles, error classes), ADR-010 (server mode), ADR-011 (quota), ADR-012 (combos)

## Context
Four gaps in how requests are routed and answered:

1. **Prompt caches die between turns.** Round-robin across accounts and tiers sends turn N+1 of a
   conversation to a different key or model, so Anthropic `cache_control`, OpenAI automatic caching
   and DeepSeek/Gemini context caching miss. Long coding sessions pay full input price every turn.
2. **Text tool calls.** Cheap/open models behind OpenAI-compatible APIs often answer a tool-using
   request with the call written as text (`<tool_call>{…}</tool_call>`, a ```` ```json ```` block,
   `[TOOL_CALLS][…]`, Llama `<|python_tag|>{…}`) instead of structured `tool_calls`. Agents then
   stop, because they got prose.
3. **Empty 200s.** Some upstreams answer 200 with no text and no tool call (`finish_reason: stop`,
   empty content, or a stream with only `message_start`/`[DONE]`). We forward the empty answer even
   though other candidates exist. The README roadmap lists "Empty-stream failover".
4. **`hub/free` on a shared server.** In server mode (ADR-010) the owner shares the hub with staff.
   NVIDIA's API Trial Terms of Service allow the trial API only "for internal testing and
   evaluation purposes, not in production" (§1.4), "without use … in production" (§1.2) and forbid
   making the service "available to others" (§4.2). Cohere's pricing page says trial keys are not
   for production or commercial use, and its FAQ positions trial keys for testing and proofs of
   concept. Routing a whole company's traffic to those keys by default does not fit those terms.

## Decision

### 1. Session stickiness (router, in memory, hashes only)
- **Session key** (hub-server `session.rs`), a SHA-256 over: the caller scope (hub key id, or
  `owner` for the local proxy key / session), the requested model string, and one signal, first
  match wins:
  | Signal | Client | Status |
  |---|---|---|
  | `x-claude-code-session-id` (+ `x-claude-code-agent-id`) header | Claude Code | confirmed (Claude Code gateway protocol docs) |
  | `session-id` / `session_id` header | Codex CLI | confirmed by third-party proxies; Codex sets `prompt_cache_key` = session id (codex-rs `client.rs`) |
  | body `prompt_cache_key` | OpenAI Chat/Responses clients | confirmed (OpenAI prompt caching guide: keys influence routing) |
  | `x-session-id`, `x-session-affinity` header | generic gateways | heuristic |
  | fingerprint of system prompt + first user message (first 4 KiB each) + `metadata.user_id` / `user` | everyone else | heuristic |
  Only the hex digest leaves the function; no prompt text is stored.
- **Cache:** `Router` keeps `session → (account, provider, model)` with a sliding TTL
  (`[router.sticky] ttl_secs = 3600`) and a size cap (`max_sessions = 10000`, oldest evicted).
  `enabled = true` by default.
- **Plan:** the normal plan is built (round-robin advances as usual, so new sessions still rotate);
  if the remembered account+model is among the healthy, allowed candidates it moves to the front and
  its reason starts with `sticky:`. If it is missing (cooling down, quota exhausted, budget, disabled,
  not allowed, lacks a needed capability) the entry is dropped and the reason says
  `sticky target … unavailable; routed normally`. After any successful answer the session is pinned
  to the attempt that served it, so a failover re-pins to the new target.
- Stickiness can keep a conversation on a lower tier after the higher tier recovers; this is the
  intended trade-off (cache hits beat a tier upgrade mid-conversation) and ends with the TTL.

### 2. Tool-call recovery (hub-translate `recover.rs`, IR level)
- Runs only when the request declared tools, `tool_choice` is not `none`, and the answer has no
  structured tool call. Works on the IR, so every client format (Anthropic Messages, OpenAI Chat,
  Responses, Gemini) gets a real tool call from its own encoder.
- The **whole** text block (trimmed) must be one of: `<tool_call>JSON</tool_call>`+ (Hermes/Qwen),
  `[TOOL_CALLS]` + JSON array/object or `name[ARGS]{…}` (Mistral), `<|python_tag|>` + JSON (Llama),
  a single fenced ```` ```json ```` / ```` ```tool_call ```` block, or a bare JSON object/array.
  Each call object may only carry `name` + `arguments`/`parameters` (+ `id`, `type`) or the OpenAI
  `{"type":"function","function":{…}}` shape.
- Every call must name a declared tool and its arguments must be a JSON object (a JSON string is
  parsed) that has every `required` key, passes top-level JSON-schema `type` checks, and has no
  extra keys when `additionalProperties: false`. Any failure → the text is left untouched.
- Non-streaming: the text part becomes tool-use parts, `stop_reason` becomes `tool_use`.
- Streaming: a filter on IR events. Only the first text block is examined; it is held while its
  whitespace-free prefix can still become one of the markers (`<tool_call>`, `[TOOL_CALLS]`,
  `<|python_tag|>`, ```` ```json{"name" ````, `{"name"`, `{"function"`, `[{"name"`, …). As soon as
  it cannot, the held events are released unchanged. The hold is capped at 64 KiB, then released.
- On by default: `[router] recover_tool_calls = true`. A recovery adds `recovered N tool call(s)
  from text` to the route reason.

### 3. Empty-reply failover (proxy)
- An answer is *empty* when it has no non-whitespace text, no tool call and no reasoning, and was not
  stopped by a content filter.
- Non-streaming (and stream:true answered with JSON): an empty answer is reported as a `Transient`
  failure (short cooldown on that account+model) and the next candidate is tried, **unless it is the
  last attempt**, in which case the empty answer is returned as before.
- Streaming: the commit point now needs a *meaningful* event (non-empty text or reasoning delta, a
  tool-use start, redacted thinking). A `Stop` without one, before any byte reached the client, is an
  empty reply → fail over the same way. The pre-commit buffer is bounded by the existing 120 s
  first-event timeout and a new 1 MiB event budget (then it commits).
- `[router] empty_reply_failover = true` by default. Removes "Empty-stream failover" from the roadmap.

### 4. Server mode excludes trial-only providers from `hub/free`
- In server mode, the router skips `nvidia` and `cohere` targets **in the built-in `hub/free`
  profile only**, with the reason `… trial terms do not cover a shared server (ADR-014)`.
  Direct calls (`nvidia/…`) and other profiles are unchanged: the admin chose those explicitly.
- `[server] free_include_trial_providers = true` (or `NINEAIHUB_FREE_INCLUDE_TRIAL=1`) puts them
  back; docs and the UI warn that the admin must hold terms that allow it.
- `/api/providers` marks those providers with `free_profile_excluded` (the reason) in server mode;
  the Providers → Free tiers card shows "Not in hub/free on a server" instead of the `hub/free` badge.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Persist stickiness in SQLite | Survives restarts | Writes on every request; prompt-derived hashes on disk | Caches upstream expire in minutes anyway |
| Hash the whole message history | Exact | Changes every turn, never hits | Prefix is what caches key on |
| Recover tool calls with a regex on any text | Catches more | Turns prose with JSON examples into calls | Conservative: whole block, declared tool, schema check |
| Fail over on empty last attempt too | Uniform | Turns a legit empty answer into a 503 | Last attempt returns the empty answer |
| Remove NVIDIA/Cohere from `hub/free` everywhere | Simple | Desktop users use their own trial keys as intended | Server mode only |

## Consequences
+ Cache hit rates survive multi-account rotation; follow-up turns are cheaper and faster.
+ Agents keep working on models that write tool calls as text.
+ Empty 200s no longer reach the client while another candidate exists.
+ Shared servers do not silently spend trial keys against their terms.
− Streams whose first text looks like a tool call are delayed until that block ends (≤ 64 KiB).
− Sticky sessions can lag a tier upgrade by up to the TTL.
− The fingerprint key can merge two conversations with an identical start from the same caller; the
  only effect is that they prefer the same account+model.

## Sources
- Claude Code gateway protocol (`x-claude-code-session-id`, `x-claude-code-agent-id`, `metadata.user_id`): https://code.claude.com/docs/en/llm-gateway-protocol
- OpenAI prompt caching (`prompt_cache_key` influences routing): https://developers.openai.com/api/docs/guides/prompt-caching
- Codex `prompt_cache_key` from the session id: https://github.com/openai/codex/blob/main/codex-rs/core/src/client.rs ; `session-id` header: https://github.com/EvanZhouDev/openai-oauth/issues/46
- NVIDIA API Trial Terms of Service §1.2, §1.4, §4.2: https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf
- Cohere pricing (trial keys not for production/commercial use): https://cohere.com/pricing ; FAQ: https://docs.cohere.com/docs/cohere-faqs
