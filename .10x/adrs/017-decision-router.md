# ADR-017: Decision router — ask a small decision model "easy or hard?" before routing

**Status:** Accepted (experimental, off by default) · **Date:** 2026-12-24 · **Feature:** decision-router
**Author:** 10x-Team (Architect + SDE + Security + QA)
**Builds on:** ADR-012 (combos), ADR-014 (session stickiness), ADR-015 (Secret Shield), ADR-005 (secrets)

## Context
Most coding-agent turns are routine (rename, explain, small edit); some are hard (multi-file
refactor, subtle bug). Today a user picks one profile or combo and every turn pays the same
model price. A cheap *decision model* can classify the task first and send easy work to cheap
targets and hard work to strong ones.

A new class of hosted "System One" decision models makes this cheap and fast. TypeSafe's **Jev**
answers structured questions (yes/no, choose-one-of-N, score) with calibrated confidences instead
of generating text. A local open-source server, **Ollaya**, speaks the same wire format, so the
same adapter works for hosted and local deciders.

### Facts verified at primary sources (2026-12-24)
| Claim (from third-party pages) | Source | Verified value |
|---|---|---|
| Endpoint `POST /v1/systemone` | TypeSafe docs <https://docs.typesafe.ai/models>, <https://docs.typesafe.ai/api> | **Yes.** Base `https://api.typesafe.ai`; US-only region `api.us.typesafe.ai` at 1.1x price. |
| Auth header | <https://docs.typesafe.ai/models> | `Authorization: Bearer $TYPESAFE_API_KEY` |
| Request schema | <https://docs.typesafe.ai/api> | `{model, state, questions:{<name>:{type, instructions, criteria}}}`; `state` is a string, object or array. |
| Decision types | <https://docs.typesafe.ai/api> | `noul` (yes/no → probability), `choice` (criteria = **object** label→description, 1–255 labels → `choice`, `confidence`, `probabilities`), `score` (criteria = **array** of 1–10 levels → `score`, `confidence`, `legend`, `probabilities`), experimental `box`. The type names are `noul`/`choice`/`score`, not "yes/no"/"choose". |
| Response | <https://docs.typesafe.ai/api> | `{model, answers:{<name>:{type, …}}, usage:{input_tokens, output_tokens}}`; no cost field from TypeSafe. Errors `400 {detail}` / `422 {detail:[…]}`. |
| Price $0.042/M input | <https://docs.typesafe.ai/models>, <https://openrouter.ai/models/typesafe/jev-1.14> | **Yes**, $0.042 per 1M input tokens, output free. Jev 1.16 has a $0.021/M introductory rate until 2026-12-31 (UTC). |
| Aliases | <https://docs.typesafe.ai/models> | `jev-latest` → `jev-1.14.0`; `jev-preview` → `jev-1.16.0`; pinned `jev-1.13.0`/`1.14.0`/`1.16.0`. |
| Context | <https://docs.typesafe.ai/models> | 64k tokens per request / 32k per question by default (262k only with the opt-in `TypeSafe-Danger-Zone-Long-Context: true` header). OpenRouter's page lists 262k. |
| Latency | <https://openrouter.ai/models/typesafe/jev-1.14> | best P50 ≈ 0.06 s through OpenRouter (0.06–0.09 s across two TypeSafe endpoints). |
| OpenRouter exposes Jev | <https://openrouter.ai/docs/guides/community/jev.md>, <https://openrouter.ai/models/typesafe/jev-1.14> | **Yes, but not as chat completions** ("chat completions SDKs will not work with it"). Model `typesafe/jev-1.14` (alias `~typesafe/jev-latest`), served at `POST https://openrouter.ai/api/v1/systemone` (TypeSafe wire format) and `POST /api/alpha/decisions`. Responses include `usage.cost` (USD). |
| Ollaya default port 11435 | <https://github.com/ollaya-dev/ollaya> | **Yes** (`http://localhost:11435`). |
| Ollaya compatibility | <https://github.com/ollaya-dev/ollaya>, <https://github.com/ollaya-dev/ollaya/blob/main/docs/api.md> | `POST /v1/systemone` (alias `/v1/decisions`) and `GET /v1/models` are stated "wire-identical" to TypeSafe's (as typesafe-sdk 0.7.1 defines them). `model` is required (no server default). No key unless `OLLAYA_API_KEY` is set. `output_tokens` is always 0. Errors are `{error, code, detail?}`. Not affiliated with TypeSafe or Ollama. |
| Laya licence Apache-2.0 | <https://github.com/ollaya-dev/ollaya> | **Yes** per the README licence section (`laya`, Convai Innovations). The `/api/show` example in docs/api.md also shows Apache-2.0 for `laya:en`, labelled illustrative. |
| Laya context | <https://github.com/ollaya-dev/ollaya/blob/main/docs/api.md> | `laya:en` 512 tokens (421M params, ONNX F16); `laya:multilingual` 1,024 tokens; `laya` (`latest`) is a router with no weights. The README recommends `winnow:e4b`. |

Not verified: the Ollaya README's claim that "Ollama 0.40 also serves nine decision models
through the same TypeSafe wire format" (we did not check Ollama's docs; the OpenAI-chat adapter
below covers Ollama either way). We did not make any real Jev or OpenRouter call.

## Decision

### 1. Integration point: a `decision` combo strategy (not a parallel router)
- `ComboStrategy::Decision` (`strategy = "decision"`). Each combo target gets an optional
  `class = "easy" | "hard"` (default `hard`). Validation needs at least one easy and one hard
  target.
- The decision call happens in hub-server **before** `Router::plan`; its result is passed in
  `RouteRequest::decision` (`class` + a reason note). The router stays pure (no I/O): it orders
  the chosen class first and the other class after it as fallback, as two groups whose tier
  label is `easy` / `hard` (so the dashboard's tier column shows the class).
- No decision, a failure, a timeout, low confidence or the feature turned off → **hard targets
  first**, easy targets as fallback. Quality never drops because the decider misbehaved.
- Users reach it like any combo: `model = "auto"` or `hub/auto` after creating a combo named
  `auto`. We rejected a built-in `hub/auto` profile because its easy/hard lists would depend on
  keys the user has; a combo is user-owned and already has UI, validation and allowlist rules.

### 2. Adapters (enum, verified wire formats only)
- **System One** (TypeSafe wire format): one `choice` question named `difficulty` with criteria
  `{easy: …, hard: …}`; reads `answers.difficulty.choice` and `.confidence`, `usage.input_tokens`,
  and `usage.cost` when present (OpenRouter). Used by three presets:
  | Preset | Base URL | Default model | Key | Hosted |
  |---|---|---|---|---|
  | `jev` | `https://api.typesafe.ai` | `jev-latest` | required | yes |
  | `openrouter-jev` | `https://openrouter.ai/api` | `typesafe/jev-1.14` | decision key, else the first enabled OpenRouter account key | yes |
  | `ollaya` (default) | `http://127.0.0.1:11435` | `laya` | none | no (unless base URL is not loopback) |
- **OpenAI chat** fallback (`openai-chat` preset): asks any chat model for
  `{"difficulty":"easy|hard","confidence":0..1}` (temperature 0, small `max_tokens`,
  `response_format: json_object`), parses the first JSON object in the reply. Default base URL
  is Ollama (`http://127.0.0.1:11434`, model `qwen3.5`), so the feature works with any local model.
- Built-in **provider files** (`providers/*.toml`) for Jev/Ollaya were considered and rejected:
  the registry describes chat upstreams the router can send a conversation to; a decision model
  cannot answer a chat request, so listing it would make it a routable (and failing) target.
  Presets live in code (`hub-server/src/decision.rs`) with the source URLs above.

### 3. Privacy (Security)
- Only a **bounded summary** is sent: the latest user message's text (truncated to
  `max_chars`, default 1,500 characters — Laya reads ~512 tokens) plus one line of counts
  (messages, tools, images). No system prompt, no earlier turns, no tool results, no images.
- The summary is built from the request **after** Secret Shield ran on it (ADR-015), and for a
  hosted decider it is masked again with the shield's detector regardless of `[shield] mode`,
  because the decider is a second third party the user did not pick as their model provider.
- A request carrying `x-9aihub-shield: off` is **never** sent to a hosted decider (the client
  explicitly opted out of masking; we will not ship raw text to an extra party). It is routed
  hard-first with the note `decision: skipped (x-9aihub-shield: off)`. Local deciders still run.
- No prompt text is stored: route reasons and the decision ledger row carry the class,
  confidence, model, latency and masked-secret count only.
- The decider key is stored in the secret store under `decision:api-key` (like provider keys,
  ADR-005); config only records the provider/base URL/model. `/api/decision*` is owner-only
  (server mode: the admin decides; members cannot change or test it).

### 4. Reliability (SRE)
- Strict timeout `timeout_ms` (default 600 ms, clamped 50–5,000). Any error, non-2xx, unparsable
  answer or timeout → hard-first plus a note; the request is never failed because of the decider.
- `min_confidence` (default 0.7): an `easy` verdict below it keeps the hard targets first.
  A `hard` verdict is followed at any confidence.

### 5. Sessions (ADR-014)
- Decide once per session: the class is memoised per session hash (same TTL/cap as
  `[router.sticky]`). Later turns reuse it without a call (`decision: easy (this session's
  first-turn decision)`). If the session already has a sticky pin but no memo (e.g. after a
  restart), no call is made; the sticky pin keeps the prompt cache.
- The session hash is now also computed when the decider is enabled.

### 6. Cost and observability
- Every decision call writes its own ledger row: `client_format = "decision"`, provider = preset
  (`typesafe`, `openrouter`, `ollaya`, `openai-chat`), model, input/output tokens, latency,
  `cost_usd` (OpenRouter's `usage.cost` when present, else input tokens × $0.042/M for Jev,
  $0 for Ollaya, `input_per_mtok`/`output_per_mtok` for the chat adapter), the hub key id, and a
  reason without text. So totals, the dashboard and per-key usage include decision cost.
- The routed request's reason starts with the decision note, e.g.
  `decision: easy (confidence 0.92, jev-1.14.0, 84 ms); combo 'auto' (decision); auto/easy #1: …`.
- `GET /api/decision` returns config, whether a key is stored, presets and in-memory counters
  (calls, easy, hard, low-confidence, failures, skipped, reused, cost).

### Config
```toml
[decision]
enabled = false          # off by default
provider = "ollaya"      # jev | openrouter-jev | ollaya | openai-chat
base_url = ""            # empty = preset default
model = ""               # empty = preset default
timeout_ms = 600
min_confidence = 0.7
max_chars = 1500
# input_per_mtok / output_per_mtok: prices for the openai-chat adapter (default 0)
```

## Alternatives considered
- **Ask the main model to self-route** — costs a full frontier call; defeats the purpose.
- **Heuristics only** (length, tool count) — free and fast but crude; kept as the context line
  the decider sees, not as the decision.
- **N-way choice among targets** (ask the decider which of N targets fits). The `choice` type
  supports 1–255 labels, so the adapter can grow into it, but per-target descriptions are hard
  for users to write well and the easy/hard split covers the cost goal. Deferred.
- **Decide every turn** — switching models mid-session kills prompt caches (ADR-014) and adds
  latency to every turn. Rejected.
- **Send the whole conversation** — more accurate, but leaks more, costs more, and local
  deciders read ~512 tokens. Rejected.

## Consequences
- + Cheap targets serve routine turns; strong targets keep hard work; one extra ~60–500 ms call
  on a session's first turn only.
- + Works fully locally (Ollaya or any Ollama chat model), no key, no data leaving the machine.
- − Experimental: classification quality is unproven for coding tasks; off by default.
- − Ledger request counts include decision rows (filterable by `client_format = "decision"`).
- − First turn latency grows by up to `timeout_ms` when the decider is slow.
