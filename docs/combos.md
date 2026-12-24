# Combo models

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

A combo is a model name you make up, such as `my-coder`, that stands for an ordered list of
`provider/model` targets. Clients send `my-coder` as the model, and the hub tries the targets in
order, falling back on errors, cooldowns and exhausted quota just as it does for profiles. Design
notes: [ADR-012](../.10x/adrs/012-combo-models.md).

Combos work on every `/v1` endpoint (OpenAI Chat Completions, Responses and Anthropic Messages)
and appear in `/v1/models` with `owned_by: "9aihub-combo"`. `hub/my-coder` works too.

## Strategies

| Strategy | Behaviour |
|---|---|
| `fallback` (default) | Always start with the first target; the rest are fallbacks in listed order |
| `round-robin` | Spread requests across targets by `weight` (1–100). The chosen target goes first; the others follow in listed order as fallbacks |
| `cheapest-first` | Order by the catalog's input + output price; targets with no known price go last |
| `decision` (experimental) | A decision model labels the session's task easy or hard; targets with that `class` go first, the others follow. No usable verdict → `hard` first. See [decision-router.md](decision-router.md) |

## Create one

**Dashboard:** **Combos › New combo**. Name it, pick a strategy, add targets, and reorder them by
dragging or with the arrows. **Test** sends a tiny request (8 output tokens) through the
combo and shows which target answered, how many attempts it took and the latency.

**CLI:**

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
9aihub combo add team-cheap deepseek/deepseek-flash=3 groq/openai/gpt-oss-120b=1 --strategy round-robin
9aihub combo list
9aihub combo test my-coder      # needs a running hub
9aihub combo rm my-coder
```

`=N` sets a round-robin weight. The CLI goes through the admin API when the hub is running and
edits `config.toml` directly when it is not.

**config.toml:**

```toml
[[router.combos]]
name = "my-coder"
description = "Claude first, GPT as backup"
strategy = "fallback"
targets = ["anthropic/claude-sonnet-5-5", "openai/gpt-6.2-sol"]

[[router.combos]]
name = "team-cheap"
strategy = "round-robin"
targets = [
  { target = "deepseek/deepseek-flash", weight = 3 },
  { target = "groq/openai/gpt-oss-120b", weight = 1 },
]
```

## Rules

- Names match `[a-z0-9][a-z0-9._-]{0,63}`, must not start with `hub`, and must not equal a
  profile id, a provider id or a model id from the catalog.
- 1–16 targets per combo, each a known `provider/model` with no duplicates; weights 1–100.
- A combo cannot be deleted while a `model_map` entry points at it.
- A combo can be the target of a `model_map` entry, so `claude-sonnet-5-5` from a client can be
  sent to `my-coder`.

## Hub keys and allowlists

If a hub key has a model allowlist, the allowlist applies to the combo **and** to its targets:

- The combo name must match the allowlist for the key to use it at all.
- Only targets whose `provider/model` also match the allowlist are tried.
- Listing the combo by its exact name (`models = ["my-coder"]`) grants the whole combo.

If no target is left, the request gets `403` in the client's error format. `/v1/models` lists
only the combos a key may use.

## API (owner only)

| Endpoint | What |
|---|---|
| `GET /api/combos` | List combos |
| `POST /api/combos` | Create (`201`); `400` on an invalid or duplicate name or unknown targets |
| `PUT /api/combos/{name}` | Replace |
| `DELETE /api/combos/{name}` | Delete |
| `POST /api/combos/{name}/test` | Send a tiny request; returns `ok`, `answered_by`, `attempts`, `latency_ms`, `status`, `reply` or `error` |

Test requests are ordinary requests: they are logged and cost a few tokens. CLI Bridge targets
are skipped by the test button, because the test runs as a remote request.
