# Profiles and routing

The router (`crates/hub-router`) turns the model name your tool sends into an ordered list of
**attempts**. Each attempt is one provider, one model and one account. The server tries them in
order until one succeeds. The router is pure logic: no I/O, with time injected, so all of it is
covered by table tests.

## How a model name is resolved

Resolution runs top to bottom. The first rule that matches wins.

1. **`model_map`**: if a glob in `[router.model_map]` matches the requested name
   (case-insensitive, `*` wildcard, longest pattern wins), the name is rewritten to its target and
   resolution continues with the new name. The route reason starts with
   `model_map '<pattern>' → <target>`.
2. **Combo**: a name from `[[router.combos]]` (`my-coder` or `hub/my-coder`) becomes a one-tier
   group of its targets, ordered by the combo's strategy. The route reason says
   `combo '<name>' (<strategy>)`. See [combos.md](combos.md).
3. **`hub/<profile>`**: selects that profile. An unknown profile is an error (`unknown model or
   profile`), not a silent fallback.
4. **`provider/model`**: e.g. `anthropic/claude-sonnet-5-5` or `openrouter/deepseek/deepseek-v4-pro-0813`.
   The model must be listed in the provider's TOML (by id or alias), unless the provider has
   `open_catalog = true` (OpenRouter, Ollama), in which case any model id is passed through.
5. **Bare model id**: e.g. `claude-sonnet-5-5` or an alias such as `deepseek-v4-flash`. Every provider
   that lists it becomes a candidate.
6. **Default profile**: anything else (for example Claude Code's own `claude-*` names when they are
   not in the registry) goes to `hub/<default_profile>`. The route reason says
   `'<name>' not recognised, using hub/balanced`.

For steps 4 and 5: if none of the matching providers has an enabled account, the request also falls
through to the default profile, and the reason says so
(`no enabled account for anthropic/claude-sonnet-5-5, using hub/balanced`).

## Building the attempt list

For a profile, tiers are walked in order and targets inside a tier in order. For each target the
router skips, **and records why**:

| Skip reason | Example text in the route reason |
|---|---|
| Tier's daily budget reached | `balanced/cheap daily budget $2.00 exhausted ($2.03 spent)` |
| Unknown provider / model not in a closed catalog | `foo/bar: unknown provider` |
| Model lacks tool support and the request has tools | `ollama/llama3.1 lacks tool support` |
| Model lacks vision and the request has images | `deepseek/deepseek-flash lacks vision` |
| Request larger than 95% of the model's context window | `… context 131072 too small for ~140000 tokens` |
| No enabled account for that provider | `openai/gpt-6.2-sol: no enabled openai account` |
| Account cooling down (whole key) | `anthropic key 'work' cooling down 412s` |
| Account cooling down for this model | `anthropic key 'work' cooling down 42s for claude-sonnet-5-5` |

Each provider's enabled accounts are **rotated round-robin** once per request, so consecutive
requests start on different keys. The same account and model pair is never tried twice in one plan,
and a plan holds at most **8 attempts**.

Each attempt's reason looks like:

```
balanced/primary #1: anthropic/claude-sonnet-5-5 via 'work'
balanced/cheap #2: deepseek/deepseek-flash via 'personal' (skipped: <everything skipped since the previous attempt>)
```

If nothing is usable you get either `no enabled account for: <model>` (you have no key for any
target) or `all candidates unavailable: <every skip reason>`.

## Error classes and cooldowns

When an attempt fails, the server classifies the upstream response with `classify(status, body)`
and reports it back to the router:

| Class | Triggered by | Effect on the account | Try next candidate? |
|---|---|---|---|
| `credential` | 401, 402, 403; 429 or any 4xx whose body mentions quota/credit (`insufficient_quota`, `credit balance`, …) | Whole key cools down **10 min**, or **60 min** for quota/credit/402 problems | Yes |
| `rate_limit` | 429 without quota text | That key + model cools down: `Retry-After` if sent (capped at 1 h), else exponential backoff 2 s, 4 s, 8 s … capped at **4 min** | Yes |
| `transient` | 5xx, 529 overloaded, 408, timeouts, connection errors | That key + model: backoff 5 s, 10 s … capped at **60 s** (or `Retry-After` if longer) | Yes |
| `context_overflow` | 400/413/422 (or 5xx) whose body says the prompt exceeds the context window | **None.** The key is fine. | Yes (automatic reroute to a larger-context model is planned for v0.2) |
| `request` | Any other 4xx: your request is invalid | **None** | **No.** The upstream error is returned to the client unchanged. |

A success clears that key's cooldowns and backoff streaks and updates its latency average (EWMA).

Two rules matter here:

- **Never punish a healthy key for a bad request.** A 400 caused by the request doesn't cool down
  the key and isn't hidden behind a fallback.
- **Fallback only before the first byte.** Once streaming to your client has started, a mid-stream
  failure is surfaced as an error. 9AIHub never splices two models' output together.

## Quota

Quota tracking feeds the same cooldowns (see [quota.md](quota.md)). A rate-limit header window
with nothing left parks that key + model until the window resets (capped at 25 h). A manual limit
that has been reached skips the whole key until its reset, with the reason
`<provider> key '<label>' quota exhausted (…), resets in Ns`. Keys at 90 % or more of a known window
are moved to the back of their provider's rotation rather than skipped.

## Budgets

`daily_budget_usd` on a tier caps what that tier may spend per day. Cost is computed from token usage
and the model's prices in the provider TOML (cache reads and writes included). When the tier's
spend for the day reaches the cap, the whole tier is skipped and routing continues with the next
tier. Counters reset when the day changes.

Before each attempt is dispatched, 9AIHub **reserves** an estimate against the tier: input tokens plus
an output allowance of 1024 tokens (or `max_tokens` if smaller), at the target's prices. A tier is
skipped once `spent + reserved` reaches the cap, so many parallel requests cannot all start against
the same last few cents. When the request finishes the reservation is replaced by the actual cost;
a failed attempt releases it. Because the output estimate is an allowance rather than a maximum,
the tier can still end up over its cap, by at most roughly one request's cost per request in
flight that wrote more output than its estimate.

## Built-in profiles

All targets are verified against the built-in registry by a unit test.

Four profiles ship: `hub/best`, `hub/balanced` (default), `hub/cheap` and `hub/free`.

### `hub/best`

| Tier | Targets (in order) |
|---|---|
| `frontier` | `anthropic/claude-fable-5-2`, `openai/gpt-6.3-astra`, `gemini/gemini-4-carbon`, `openrouter/anthropic/claude-fable-5.2`, `openrouter/openai/gpt-6.3-astra`, `openrouter/google/gemini-4-carbon` |
| `strong` | `anthropic/claude-opus-5-5`, `gemini/gemini-4-argon`, `openrouter/anthropic/claude-opus-5.5` |

### `hub/balanced` (default)

| Tier | Targets (in order) |
|---|---|
| `primary` | `anthropic/claude-sonnet-5-5`, `openai/gpt-6.2-sol`, `gemini/gemini-helium`, `openrouter/anthropic/claude-sonnet-5.5`, `openrouter/openai/gpt-6.2-sol`, `openrouter/google/gemini-helium` |
| `cheap` | `deepseek/deepseek-v4-pro`, `deepseek/deepseek-flash`, `openrouter/deepseek/deepseek-v4-pro-0813`, `openrouter/deepseek/deepseek-v4.1-flash-1214`, `gemini/gemini-3.8-flash`, `anthropic/claude-haiku-5-5`, `openai/gpt-6-luna`, `openrouter/anthropic/claude-haiku-5.5`, `openrouter/openai/gpt-6-luna` |
| `local` | `ollama/qwen3-coder`, `ollama/qwen3.5` |

### `hub/subscription`

Uses your subscriptions through their official CLIs first ([CLI Bridge](cli-bridge.md),
experimental, off by default, local requests only, text only), then the `hub/balanced` tiers.

| Tier | Targets (in order) |
|---|---|
| `subscription` | `claude-cli/default`, `codex-cli/default`, `gemini-cli/default` |
| `primary`, `cheap`, `local` | same as `hub/balanced` |

Bridges that are disabled, busy, or not allowed for the request are skipped with a route reason.

### `hub/cheap`

| Tier | Targets (in order) |
|---|---|
| `cheap` | `deepseek/deepseek-flash`, `openrouter/deepseek/deepseek-v4.1-flash-1214`, `anthropic/claude-haiku-5-5`, `openai/gpt-6-luna`, `openrouter/anthropic/claude-haiku-5.5`, `openrouter/openai/gpt-6-luna`, `gemini/gemini-3.5-flash-lite`, `deepseek/deepseek-v4-pro` |
| `local` | `ollama/qwen3-coder`, `ollama/qwen3.5` |

### `hub/free`

Only models listed in a provider's `[free_tier]` block (a unit test enforces this), strongest free
coding models first, then local models.

| Tier | Targets (in order) |
|---|---|
| `free` | `nvidia/moonshotai/kimi-k3`, `nvidia/deepseek-ai/deepseek-v4-pro`, `openrouter/z-ai/glm-5.3:free`, `nvidia/z-ai/glm-5.3`, `gemini/gemini-3.8-flash`, `cerebras/qwen-3.8-27b`, `groq/qwen/qwen3.8-27b`, `cohere/command-a-plus-05-2026`, `cerebras/gpt-oss-120b`, `groq/openai/gpt-oss-120b`, `sambanova/gpt-oss-120b`, `requesty/google/gemma-4-31b-it`, `gemini/gemini-3.5-flash-lite` |
| `local` | `ollama/qwen3-coder`, `ollama/qwen3.5` |

At most 8 attempts are planned per request (`MAX_ATTEMPTS`), so only the first eight targets you
have keys for are tried. Free tiers are tightly rate limited; a 429 puts that key and model in a
cooldown and the next target is tried.

**Cost.** A request routed through `hub/free` to a model in the provider's `free_tier.models` is
recorded at $0 (`Registry::cost_on_tier`). Models whose listed price is already 0 (OpenRouter
`:free`, NVIDIA, Cohere, Requesty's free models) cost $0 however they are reached. Gemini, Groq and
Cerebras bill the same model ids on paid keys, so calling them directly or through another profile
keeps the listed price. If you put a paid key for one of those providers in `hub/free`, its usage is
under-reported.

**Existing configs.** `config.toml` stores the full profile list, so configs written by 0.1.0 do
not have `hub/free`. On the first load after upgrading it is appended once and recorded in
`profiles_added`; if you delete it later it stays deleted.

## Recipes

**Use free tiers for background calls:**

```toml
[router.model_map]
"claude-haiku-*" = "hub/free"
```


**Send Claude Code's Haiku background calls to the cheap profile:**

```toml
[router.model_map]
"claude-haiku-*" = "hub/cheap"
"claude-*"       = "hub/balanced"
```

**Pin one tool to one model.** Send the concrete name from the client (`openai/gpt-6.2-sol`); no
profile is involved.

**Cap your experiments:** create a profile whose only tier has `daily_budget_usd = 1.0`.
