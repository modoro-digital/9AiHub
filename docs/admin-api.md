# Admin API (local, used by the desktop app)

Base: `http://127.0.0.1:31391`. JSON in/out. Errors: `{"error": "message"}` with 4xx/5xx.

## Authentication

9AIHub has two separate secrets in `config.toml`:

| Secret | Prefix | Accepted on | Where it lives |
|---|---|---|---|
| `api_key` (proxy key) | `sk-hub-` | `/v1/*` only (`Authorization: Bearer` or `x-api-key`) | written into client configs by `connect` |
| `admin_token` | `sk-hub-admin-` | `/api/*` only (`Authorization: Bearer`) | `config.toml` (0600), desktop IPC, CLI. Never written into client configs |

Every `/api/*` request must also:

- come from a **loopback** TCP peer (`127.0.0.1` / `::1`), and
- carry **no** `Forwarded`, `X-Forwarded-For`, `X-Forwarded-Host` or `X-Real-IP` header, which
  reverse proxies and tunnels add. Such requests get `403`.

So a leaked proxy key (from a tool's config or a tunnel) cannot read or change accounts, and the
admin API is never reachable through a tunnel. Wrong or missing token → `401`.

All routes (including `/health`, `/v1/*` and the static UI) check the `Host` header: only
`127.0.0.1`, `localhost`, `[::1]` (any port), the configured `host`, the bound address and names in
`NINEAIHUB_ALLOWED_HOSTS` (comma-separated) are served; anything else gets `421` (DNS-rebinding
defence).

Types mirror Rust structs in `hub-store` (RequestLog, Stats, DailyPoint, Account), `hub-router`
(Profile, Tier, AccountHealth) and `hub-connect` (ClientInfo, ConnectReport). Field names are snake_case.

| Method | Path | Body | Response |
|---|---|---|---|
| GET | /api/status | – | `{version, host, port, base_url, uptime_s, default_profile, squeeze_enabled, secrets_backend, api_key}` (`api_key` = the proxy key, for the Connect screen) |
| GET | /api/stats?range=today\|7d\|30d | – | `{range, stats: Stats, series: DailyPoint[]}` |
| GET | /api/requests?limit=100 | – | `RequestLog[]` newest first |
| GET | /api/events | – | SSE: `event: request` data RequestLog; `event: health` data AccountHealth[] (every 5s) |
| GET | /api/providers | – | `ProviderView[]` = `{id,name,wire,base_url,tier,key_url,docs,auth_kind,open_catalog,custom,models:ModelInfo[],accounts:AccountView[]}` (`custom: true` for endpoints created with `POST /api/custom-providers`); `AccountView = Account & {health: AccountHealth}` |
| POST | /api/custom-providers | `{name, wire: "openai-chat"\|"anthropic-messages", base_url, models: [{id, context?, input_per_mtok?, output_per_mtok?, caps?}], api_key?}` | `{provider: Provider, account: Account}` (201). See [Custom endpoints](#custom-endpoints) |
| DELETE | /api/custom-providers/{id} | – | 204. Only `custom-*` ids (else `400`); `404` if unknown; `409` while a profile or `model_map` still targets it |
| POST | /api/providers/{id}/accounts | `{label, api_key?, base_url?}` | `Account` (201) |
| PATCH | /api/accounts/{id} | `{label?, enabled?, base_url?, api_key?}` | `Account`. A stored key is bound to its origin: changing `base_url` to another scheme/host/port (or clearing it) needs `api_key` in the same request, else `400 "re-enter the API key when changing the base URL"` |
| DELETE | /api/accounts/{id} | – | 204 |
| POST | /api/accounts/{id}/test | `{model?}` | `{ok, latency_ms, model, error?}` |
| GET | /api/profiles | – | `{default_profile, profiles: Profile[]}` |
| PUT | /api/profiles | `{default_profile, profiles: Profile[]}` | same |
| GET | /api/settings | – | `{squeeze: SqueezeConfig, retention_days, model_map}` |
| PUT | /api/settings | same shape | same |
| GET | /api/clients | – | `ClientInfo[]` |
| POST | /api/clients/{id}/connect | – | `ConnectReport` |
| POST | /api/clients/{id}/disconnect | – | `ConnectReport` |
| GET | /api/models | – | flat `[{id: "provider/model", provider, name?, context, max_output?, input_per_mtok, output_per_mtok, caps, available}]` plus `hub/<profile>` entries. See [Models](#models) |

## Models

`GET /api/models` lists every catalog model plus one `hub/<profile>` entry per routing profile
(profiles come first).

- `caps` is the model's capability list (`"tools"`, `"vision"`, `"streaming"`, `"thinking"`,
  `"prompt_cache"`). For a `hub/<profile>` entry it is the union over the profile's targets whose
  provider has an enabled account (the router skips targets that lack a capability a request
  needs, such as images), so it is `[]` when no target is reachable.
- `available` is true when the provider has at least one enabled account (for a profile: when at
  least one target does).
- `name` (display name; the description for a profile) and `max_output` are omitted when unknown.
  Profiles report `context = 0` and zero prices: the served model decides.

The proxy marks each response with `x-9aihub-route: <provider>/<model>` (the target that served
it) and `x-9aihub-attempts: <n>` (`> 1` means it fell back). Both are listed in CORS
`Access-Control-Expose-Headers`, so the desktop webview can read them.

## Custom endpoints

`POST /api/custom-providers` adds an OpenAI- or Anthropic-compatible server (LM Studio, vLLM,
LiteLLM, a company gateway…) without a restart:

- The id is `custom-<slug of name>` (`[a-z0-9-]`, at most 40 chars; `-2`, `-3`… when taken), so a
  name can never escape the providers directory.
- The provider is written to `<config dir>/providers/<id>.toml` (atomic write, validated by the same
  parser as built-in files) with `tier = "custom"` and `open_catalog = true` (unlisted model ids are
  passed through). A trailing `/v1` on `base_url` is stripped.
- `models` needs at least one entry. `context` defaults to 128000, prices to 0, `caps` to
  `["tools", "streaming"]`.
- Auth: with `api_key`, `openai-chat` uses `Authorization: Bearer`, `anthropic-messages` uses
  `x-api-key` (+ `anthropic-version: 2023-06-01`); the key goes to the secret store, never into the
  TOML. Without `api_key` the endpoint is keyless (`auth = none`). Either way one enabled account
  is created, so `custom-<slug>/<model>` is routable at once.
- The registry is swapped live (admin API, proxy and router all read the new catalog).
- `DELETE /api/custom-providers/{id}` removes the file, the provider's accounts and their secrets.

Validation errors are `400 {"error": "..."}` (empty/long name, unknown `wire`, non-http(s) URL or
URL with credentials/query, no models, model id with spaces, `context = 0`, negative price,
duplicate model id).

Proxy endpoints (clients): `POST /v1/chat/completions` (OpenAI), `POST /v1/messages` (Anthropic),
`GET /v1/models`. Clients authenticate with the proxy key as `Authorization: Bearer` or `x-api-key`;
the admin token is rejected there.

`GET /health` needs no auth and returns `{"status": "ok", "service": "9aihub", "version": "…"}`.
The desktop app uses the `service` signature to attach to a hub that `9aihub serve` already runs.

## Proxy behaviour notes

- Request bodies are limited to 32 MiB; larger ones get `413` in the client's error format.
  A missing or empty `model` (or one over 256 chars) is a `400` in the client's format.
- A stream is committed to an upstream attempt only at its first content event (text, thinking,
  tool call) or a normal stop; an upstream error before that falls back to the next candidate.
- If the upstream stream ends without a terminal event (OpenAI `finish_reason`/`[DONE]`,
  Anthropic `message_delta.stop_reason`/`message_stop`, Gemini `finishReason`), the client gets an
  error event in its format instead of a clean end, and the request is logged with status `502`
  and `error = "upstream stream ended unexpectedly"`.
- Mid-stream upstream errors keep their type (`overloaded_error`, `rate_limit_error`, …).
  When every attempt fails: all rate-limited/credential → `429`, upstream overloaded (HTTP 529 or
  `overloaded_error`) → `529 overloaded_error`, else `503`. The upstream `Retry-After` is passed on.
- When every candidate is in a local cooldown: rate limits → `429` with `Retry-After` (seconds
  until the soonest one is available); transient errors → the soonest candidate is tried once anyway.
- `stream: true` answered by the upstream with plain JSON is re-emitted as a stream in the client's
  format (the account is not cooled down).
- A client that disconnects before the response starts is logged with status `499`.
- Upstream error text stored in `requests.error`/`route_reason` and account health is capped at
  300 characters per upstream message and redacted (`sk-…`, `AIza…`, long token-like strings).
