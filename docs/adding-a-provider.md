# Adding a provider

Providers are **data**, not code. Each one is a TOML file in [`providers/`](../providers/), embedded
into the binary at compile time. If the provider speaks a wire format 9AIHub already supports, adding
it is a TOML file and one line of Rust.

Supported wire formats:

| `wire` | API | Used by |
|---|---|---|
| `openai-chat` | `POST {base_url}/v1/chat/completions` | OpenAI, OpenRouter, DeepSeek, Groq, Mistral, Together, Ollama and most "OpenAI-compatible" APIs |
| `anthropic-messages` | `POST {base_url}/v1/messages` | Anthropic, Z.ai, MiniMax, Moonshot (their Anthropic-compatible endpoints) |
| `gemini` | `generateContent` / `streamGenerateContent` | Google Gemini |

A new wire format needs an encoder/decoder in `crates/hub-translate`. Open an issue first.

The path is fixed: if `base_url` already ends in `/v1` it is used as is, otherwise `/v1` is
appended. A provider whose chat endpoint is not `…/v1/chat/completions` or `…/v1/messages` (for
example Z.ai's `/api/paas/v4/chat/completions`) can only be added through another endpoint it
offers, such as an Anthropic-compatible one.

## 1. Write the file

`providers/<id>.toml`. The file name must be exactly `<id>.toml`.

```toml
# verified: 2026-12-21 https://example.com/docs/models
# verified: 2026-12-21 https://example.com/pricing
# Prices in USD per 1M tokens, standard tier. Mention anything unusual (peak pricing, tiers…).
id = "acme"
name = "Acme AI"
wire = "openai-chat"
base_url = "https://api.acme.ai"          # no trailing /v1: the wire format adds the path
auth = { kind = "bearer" }
docs = "https://docs.acme.ai"
key_url = "https://console.acme.ai/keys"
tier = "cheap"

[headers]                                  # optional static headers
X-Client = "9AIHub"

[[models]]
id = "acme-coder-2"
name = "Acme Coder 2"
context = 256000
max_output = 32000
input_per_mtok = 0.50
output_per_mtok = 2.00
cache_read_per_mtok = 0.05
caps = ["tools", "streaming", "prompt_cache"]
aliases = ["acme-coder-2-20261201"]
```

## 2. Register it

Add a line to `BUILTIN_PROVIDER_FILES` in
[`crates/hub-registry/src/lib.rs`](../crates/hub-registry/src/lib.rs), keeping alphabetical order:

```rust
("acme.toml", include_str!("../../../providers/acme.toml")),
```

A test fails if this list and the `providers/` directory disagree.

## 3. Test

```bash
cargo test -p hub-registry
cargo test -p hub-router      # built-in profiles must still reference valid models
```

If you also add the provider's models to a built-in profile in `crates/hub-router/src/lib.rs`, the
router tests check that every target exists in the registry.

## Schema reference

### Provider

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | string | yes | `[a-z0-9-]+`. Must match the file name. Used in model names (`acme/acme-coder-2`). |
| `name` | string | yes | Display name; must not be empty. |
| `wire` | string | yes | `openai-chat`, `anthropic-messages` or `gemini`. |
| `base_url` | string | yes | `http://` or `https://` with a host. A trailing `/` is stripped. Users can override it per account. |
| `auth` | inline table | yes | `{ kind = "bearer" }` → `Authorization: Bearer <key>`; `{ kind = "header", header = "x-api-key" }` → custom header (name must not be empty); `{ kind = "none" }` → no key (local servers). |
| `headers` | table | no | Extra static headers sent on every request (e.g. `anthropic-version`). |
| `docs` | string | no | Link shown in the UI. |
| `key_url` | string | no | Where users create a key; shown in the UI's add-key dialog. |
| `tier` | string | no | Hint for profiles and the UI: `subscription`, `paid`, `cheap`, `free`, `local` (or `custom`, used by endpoints created from the app). Default `paid`. |
| `open_catalog` | bool | no | `true` lets users route to model ids not listed here (OpenRouter, Ollama). Default `false`. |
| `models` | array of tables | yes for built-ins | At least one model in built-in files. |

### Model (`[[models]]`)

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | string | yes | Exactly what the provider's API expects. May contain `/` (e.g. OpenRouter's `vendor/model`). |
| `name` | string | no | Display name. |
| `context` | integer | yes | Context window in tokens; must be > 0. The router skips a model when the request needs more than 95% of it. |
| `max_output` | integer | no | Max output tokens. |
| `input_per_mtok` | float | no | USD per 1M input tokens. Default 0 (free/local). |
| `output_per_mtok` | float | no | USD per 1M output tokens. Default 0. |
| `cache_read_per_mtok` | float | no | Cache-hit input price. Defaults to the input price when costing. |
| `cache_write_per_mtok` | float | no | Cache-write price. Defaults to 1.25× input when costing. |
| `caps` | array | no | Any of `tools`, `vision`, `streaming`, `thinking`, `prompt_cache`. The router skips models without `tools` for requests that carry tools, and without `vision` for requests with images. **List capabilities accurately.** |
| `aliases` | array of strings | no | Other ids clients may send (dated snapshots, legacy names). |

### Validation rules

The loader rejects a file (with the file name in the error) when:

- `id` is empty or contains anything other than lowercase letters, digits and `-`;
- `name` is blank;
- `base_url` doesn't start with `http://`/`https://` or has no host;
- `auth.kind = "header"` with an empty `header`;
- a model has an empty `id` or `context = 0`;
- any price is negative, NaN or infinite;
- two models share an id or alias (case-insensitive) within the provider.

The built-in tests additionally require that each file starts with a `# verified: <date> <url>`
comment, that its `id` matches its file name, and that it lists at least one model.

## Conventions for pull requests

- **Cite sources.** One `# verified: YYYY-MM-DD <url>` line per page you checked (model list, pricing).
- **USD per 1M tokens**, standard (non-batch) tier. Note peak/off-peak or tiered pricing in a comment.
- **Official API keys only.** No web-scraped "free" endpoints, no subscription-token reuse
  (see the README's *Subscriptions & Terms of Service* section).
- Price-only updates are welcome as small PRs. Use the commit type `feat(providers):` or
  `fix(providers):`.

## Local-only overrides

Don't need it upstream? Drop the same file in `<config dir>/providers/` (see
[configuration.md](configuration.md)). No rebuild needed; restart 9AIHub. A file with a built-in `id`
replaces that provider entirely.

## Custom endpoints from the app

For a self-hosted or private OpenAI-/Anthropic-compatible server you don't need to write TOML:
open **Providers → Custom endpoints → Add OpenAI-compatible / Add Anthropic-compatible** in the
desktop app, enter a name, base URL, model ids (with optional context and prices) and an optional
API key. 9AIHub writes `<config dir>/providers/custom-<slug>.toml`, stores the key in the secret
store (never in the file), creates an account and makes `custom-<slug>/<model>` routable
immediately, without a restart. Deleting it from the provider drawer removes the file, its accounts
and their keys. The same is available over the admin API (`POST /api/custom-providers`, see
[admin-api.md](admin-api.md#custom-endpoints)). The generated file is a normal provider file:
you can edit it by hand (restart to apply).
