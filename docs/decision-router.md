# Decision router (experimental)

> Off by default. Design and sources: [ADR-017](../.10x/adrs/017-decision-router.md).

A combo with the `decision` strategy asks a small **decision model** whether the task is easy or
hard before routing. Easy work goes to the combo's cheap targets, hard work to its strong targets.
If the decider is off, slow, wrong or unsure, the strong targets go first, so quality never drops
because of the decider.

## Set it up

1. Create a combo with the `decision` strategy and give every target a class (`easy` or `hard`;
   a target without a class counts as `hard`). You need at least one of each.

   ```sh
   9aihub combo add auto anthropic/claude-sonnet-5-5@hard deepseek/deepseek-flash@easy \
     gemini/gemini-3.8-flash@easy --strategy decision
   ```

   Or on the **Combos** page: strategy **Decision**, then pick easy/hard per target.

2. Pick a decider in **Settings → Decision router** (or `config.toml`, below), press **Test**,
   then turn it on.

3. Point your tool at the model `auto` (or `hub/auto`).

## Deciders

| Choice | Wire format | Default base URL / model | Key | Data leaves the machine |
|---|---|---|---|---|
| **Ollaya** (default) | System One | `http://127.0.0.1:11435` / `laya` | none | no |
| **Any chat model** | OpenAI chat, asked for JSON | `http://127.0.0.1:11434` (Ollama) / `qwen3.5` | optional | only if the base URL is not local |
| **Jev (hosted)** | System One | `https://api.typesafe.ai` / `jev-latest` | TypeSafe key | yes (masked excerpt) |
| **Jev via OpenRouter** | System One | `https://openrouter.ai/api` / `typesafe/jev-1.14` | decision key, else your OpenRouter account key | yes (masked excerpt) |

- **System One** is TypeSafe's decision API: `POST /v1/systemone` with
  `{model, state, questions}`. 9AIHub asks one `choice` question (`difficulty`, labels `easy` and
  `hard`) and reads the chosen label and its `confidence`
  ([TypeSafe API reference](https://docs.typesafe.ai/api)).
- **Jev** pricing per TypeSafe and OpenRouter: $0.042 per 1M input tokens, output free
  ([TypeSafe models](https://docs.typesafe.ai/models),
  [OpenRouter](https://openrouter.ai/models/typesafe/jev-1.14)). OpenRouter serves Jev only on
  its System One / Decisions endpoints, not as a chat model
  ([OpenRouter guide](https://openrouter.ai/docs/guides/community/jev.md)).
- **[Ollaya](https://github.com/ollaya-dev/ollaya)** is an independent, Apache-2.0 local server
  that states its `/v1/systemone` endpoint is wire-identical to TypeSafe's. It runs on port 11435
  and needs no key. `laya` is a router over the Apache-2.0 Laya models (`laya:en` reads 512
  tokens, `laya:multilingual` 1,024); the README recommends `winnow:e4b`. Install it from its
  README, pull a model, and keep it warm (`keep_alive`) so the first decision fits the timeout.
- **Any chat model**: small local models such as Qwen or Llama work through Ollama, LM Studio or
  any OpenAI-compatible server. Set `input_per_mtok` / `output_per_mtok` if it costs money.

## What is sent

Only a bounded summary, never the whole conversation:

```
Latest user request:
<the latest user message's text, at most max_chars characters>

Context: 14 earlier messages, 23 tools available, images: no.
```

No system prompt, earlier turns, tool results or images. For a hosted decider the summary is
masked by the [Secret Shield](secret-shield.md) detector, even when `[shield] mode = "off"`, and a
request with `x-9aihub-shield: off` is **never** sent to a hosted decider (it is routed
hard-first). Nothing of the prompt is stored: route reasons and ledger rows hold the class,
confidence, model and latency only. In server mode only the admin can change or test these
settings.

## Sessions

The decision is made once per session, on its first turn, and reused for later turns, so the
conversation stays on one model and keeps its prompt cache
([session stickiness](profiles-and-routing.md)). A session that is already pinned is not sent to
the decider again.

## Route reasons

The request's route reason starts with the decision, for example:

```
decision: easy (confidence 0.92, jev-1.14.0, 84 ms); combo 'auto' (decision); auto/easy #1: deepseek/deepseek-flash via 'Personal'
decision: easy at confidence 0.55 < 0.70, hard targets first (laya:en, 40 ms)
decision: failed (timeout after 600 ms); hard targets first
decision: skipped (x-9aihub-shield: off; not sent to a hosted decider); hard targets first
decision: easy (this session's first-turn decision)
```

The dashboard's tier column shows `easy` or `hard`.

## Cost

Every decision call is its own ledger row with `client_format = "decision"` and provider
`typesafe`, `openrouter`, `ollaya` or `openai-chat`, so totals, per-key usage and the dashboard
include it. Cost is OpenRouter's reported `usage.cost` when present, else input tokens × $0.042/M
for Jev, $0 for Ollaya, and your configured prices for a chat model.

## Configuration

```toml
[decision]
enabled = false          # off by default
provider = "ollaya"      # ollaya | openai-chat | jev | openrouter-jev
base_url = ""            # empty = the provider's default
model = ""               # empty = the provider's default
timeout_ms = 600         # 50-5000; on timeout the strong targets go first
min_confidence = 0.7     # an "easy" verdict below this keeps the strong targets first
max_chars = 1500         # longest excerpt of the latest user message
# input_per_mtok = 0.0   # chat adapter only, for cost tracking
# output_per_mtok = 0.0
```

The API key is kept in the secret store (`decision:api-key`), never in `config.toml`.

## API (owner only)

- `GET /api/decision`: config, `has_key`, the effective URL/model/hosted flag, presets, counters.
- `PUT /api/decision`: replace `[decision]` (validated).
- `PUT /api/decision/key` `{ "key": "…" }`, `DELETE /api/decision/key`.
- `POST /api/decision/test` `{ "prompt"?: "…", "config"?: {…} }`: ask the decider once (also
  with unsaved settings). Writes a ledger row like a real decision.

## Limits

- Experimental: how well the deciders classify coding tasks is not measured yet.
- A session's first turn waits up to `timeout_ms` for the decider.
- Only easy/hard today. The System One `choice` type allows up to 255 labels, so "pick one of N
  targets" can come later.
