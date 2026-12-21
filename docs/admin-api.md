# Admin API (local, used by the desktop app)

Base: `http://127.0.0.1:31391`. JSON in/out. Errors: `{"error": "message"}` with 4xx/5xx.

## Authentication

9AIHub has two separate secrets in `config.toml`:

| Secret | Prefix | Accepted on | Where it lives |
|---|---|---|---|
| `api_key` (proxy key) | `sk-hub-` | `/v1/*` only (`Authorization: Bearer` or `x-api-key`) | written into client configs by `connect` |
| `admin_token` | `sk-hub-admin-` | `/api/*` only (`Authorization: Bearer`) | `config.toml` (0600), desktop IPC, CLI. Never written into client configs |
| `viewer_token` (optional) | `sk-hub-view-` | `/view/api/*` only (`Authorization: Bearer`) | absent until `9aihub share` / `POST /api/share`; shared as a link fragment. See [Viewer API](#viewer-api-read-only) |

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
View hosts (`view_hosts` in the config, `NINEAIHUB_VIEW_HOSTS`) are accepted only for `/view/*` and
the static UI, never for `/api/*`, `/v1/*` or `/health`.

Types mirror Rust structs in `hub-store` (RequestLog, Stats, DailyPoint, Account), `hub-router`
(Profile, Tier, AccountHealth) and `hub-connect` (ClientInfo, ConnectReport). Field names are snake_case.

| Method | Path | Body | Response |
|---|---|---|---|
| GET | /api/status | – | `{version, host, port, base_url, uptime_s, default_profile, squeeze_enabled, secrets_backend, api_key}` (`api_key` = the proxy key, for the Connect screen) |
| GET | /api/stats?range=today\|24h\|7d\|30d\|90d\|all | – | `{range, since_ms, stats: Stats, series: DailyPoint[], bucket: "hour"\|"day", timeline: SeriesPoint[], insights: Insights}`. See [Usage analytics](#usage-analytics) |
| GET | /api/usage/breakdown?range=…&by=provider\|model\|client\|profile | – | `{range, by, rows: BreakdownRow[]}` |
| GET | /api/topology?window=15m | – | `{window, window_s, since_ms, generated_ms, nodes: TopoNode[], edges: TopoEdge[]}` |
| GET | /api/requests?limit=100 | – | `RequestLog[]` newest first |
| GET | /api/events | – | SSE: `event: request` data RequestLog; `event: flow` data FlowEvent (right after each `request`); `event: health` data AccountHealth[] (every 5s) |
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
| GET | /api/clients | – | `ClientInfo[]` = `{id, name, detected, connected, mode, config_path, instructions, description, docs_url, mappable}` |
| GET | /api/clients/{id} | – | `ClientDetails` = `ClientInfo & {protocol: "anthropic"\|"openai", endpoint, slots: ModelSlot[], model_overrides}`; `ModelSlot = {key, label, description, setting, default, value, managed}`. `404` for unknown ids |
| POST | /api/clients/{id}/connect | optional `{model_overrides: {<slot key>: <model>}}` | `ConnectReport`. Applies exactly this mapping (dropped overrides are undone). `400` for an unknown slot key or malformed model id, `409` with instructions for manual clients |
| POST | /api/clients/{id}/preview | optional `{model_overrides}` | `{instructions}`: the copy-paste config with that mapping; nothing is written |
| POST | /api/clients/{id}/disconnect | – | `ConnectReport` |
| GET | /api/share | – | `ShareState` = `{enabled, token: string\|null, local_link, view_hosts: string[], links: string[], ui_served, rate_limit: {burst, per_sec}}` |
| POST | /api/share | optional `{rotate?: bool, host?: string}` | `ShareState`. Creates the viewer token if missing; `rotate` replaces it; `host` records a view host (`https://x.example/` → `x.example`) |
| DELETE | /api/share | – | `ShareState` (`enabled: false`). Deletes the viewer token and the view hosts |
| GET | /api/models | – | flat `[{id: "provider/model", provider, name?, context, max_output?, input_per_mtok, output_per_mtok, caps, available}]` plus `hub/<profile>` entries. See [Models](#models) |

## Usage analytics

### Ranges

`range` (default `today`) is one of:

| range | window (`since_ms`) | `series` (DailyPoint[]) | `bucket` / `timeline` |
|---|---|---|---|
| `today` | local midnight → now | 1 day | `hour`: midnight → current hour |
| `24h` | now − 24 h → now | 2 days | `hour`: 24 buckets ending with the current hour |
| `7d` / `30d` / `90d` | local midnight N−1 days ago → now | N days | `day`: N buckets |
| `all` | everything | first logged day → today (≤ 3660) | `day`: same days |

Anything else is `400`. `series` keeps its old shape for older clients; new clients read `timeline`.
Hourly buckets are UTC hours, so they line up with local hours in whole-hour time zones.

### `GET /api/stats`

`Stats` (all old fields unchanged) gains:

| Field | Meaning |
|---|---|
| `cache_read_tokens`, `cache_write_tokens` | Prompt-cache tokens reported by upstreams |
| `cached_tokens` | `cache_read_tokens + cache_write_tokens` |
| `p50_latency_ms`, `p95_latency_ms` | Nearest-rank percentiles over **successful** requests (`status < 400`, no error); `0` when none |
| `error_rate` | `errors / requests` (0..1) |
| `fallbacks`, `fallback_rate` | Requests with `attempts > 1`, and their share |

`saved_tokens` is what Squeeze removed; `saved_usd` is Squeeze plus cheaper fallbacks vs. a direct baseline.

`SeriesPoint = {ts_ms, requests, errors, input_tokens, output_tokens, cached_tokens, cost_usd, saved_tokens, saved_usd}`
(`ts_ms` = bucket start; zero-filled, oldest first).

`Insights` (each field `Insight | null`):

| Field | Definition |
|---|---|
| `fastest_provider` | Lowest p50 latency among providers with ≥ 5 successful requests in range (`p50_ms` set) |
| `most_used_provider` | Most requests |
| `most_used_model` | Most requests per (provider, model); `key` = model, `provider` = provider |
| `most_used_client` | Most requests among detected clients (tools) |
| `biggest_saver` | Detected client with the largest `saved_usd` (> 0) |

`Insight = {key, provider?, requests, share (0..1 of all requests in range), p50_ms?, saved_tokens, saved_usd}`.
Ties go to the alphabetically first key.

### `GET /api/usage/breakdown`

`by` (default `provider`): `provider`, `model`, `client` or `profile`; anything else is `400`.
Rows are sorted by `requests` (desc), then `key`:

`BreakdownRow = {key, provider?, requests, errors, fallbacks, input, output, cached, cost_usd, saved_tokens, saved_usd, p50_ms}`

- `provider` is set only for `by=model` (the same model id served by two providers gives two rows).
- `p50_ms` is the median latency of the row's successful requests, `null` if it has none.
- NULL columns get a stable key: provider/model `"unrouted"` (failed before a target was picked),
  client `"unknown"` (no recognised User-Agent), profile `"direct"` (a `provider/model` request).

### `GET /api/topology`

Live traffic graph for the last `window` (`<n>s`, `<n>m` or `<n>h`, 10 s – 24 h, default `15m`; else `400`).

- `nodes`: clients (busiest first), then the hub, then providers (busiest first):
  `{id, kind: "client"|"hub"|"provider", key, requests, errors, fallbacks, tokens, last_seen_ms, models?}`.
  Ids are `client:<client>`, `hub` and `provider:<provider>`; `models` (providers only) is
  `[{model, requests}]`, busiest first. `tokens` = input + output.
- `edges`: one `client:<c> → hub` per client and one `hub → provider:<p>` per provider:
  `{source, target, requests, errors, fallbacks, tokens, last_seen_ms}`. Requests that failed before a
  target was picked count on the client edge only.

### `flow` events

Every request log on `/api/events` is followed by a compact `flow` event for animations:

`FlowEvent = {id, ts_ms, client ("unknown" if not detected), requested_model, provider|null, model|null, status, ok, fallback (attempts > 1), attempts, latency_ms, tokens, cost_usd}`

### Storage and performance

Schema v2 adds an hourly rollup table (`usage_hourly`, maintained by triggers on insert/delete,
backfilled on upgrade) and partial indexes over successful requests for latency percentiles.
Totals, insights, breakdowns and series read the rollup (plus the raw ledger for a partial first
hour); percentiles walk an index in latency order. With 100k logged requests every query answers
in under 50 ms in release builds (`cargo test --release -p hub-store -- --ignored perf_`).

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
`POST /v1/responses` (OpenAI Responses API, stateless; used by Codex CLI, see
[clients.md](clients.md#codex-cli-auto)), `GET /v1/models`. Clients authenticate with the proxy key as `Authorization: Bearer` or `x-api-key`;
the admin token is rejected there.

`GET /health` needs no auth and returns `{"status": "ok", "service": "9aihub", "version": "…"}`.
The desktop app uses the `service` signature to attach to a hub that `9aihub serve` already runs.

## CLI bridges (experimental)

See [cli-bridge.md](cli-bridge.md). Bridges are not listed by `GET /api/providers` and cannot take
accounts.

| Method | Path | Notes |
|---|---|---|
| `GET` | `/api/bridges` | Each bridge: `id`, `name`, `vendor`, `cli_name`, `command`, `login`, `terms_url`, `docs`, `models`, `enabled`, `max_concurrency`, `timeout_secs`, `tools`, `command_override` (bool; the path itself is not exposed), `running`, `detected` (`path`, `version`, `error`), `health`. |
| `PATCH` | `/api/bridges/{id}` | Any of `enabled`, `max_concurrency` (1..=16), `timeout_secs` (5..=3600), `tools` (`"skip"`/`"ignore"`). `command` is not accepted. Saved to `config.toml`. |
| `POST` | `/api/bridges/{id}/test` | Body `{ "model"?: string }`. Runs one tiny prompt through the CLI, even while disabled. Returns `{ ok, latency_ms, model, reply?, error? }`. |

Request logs gain an optional `billing` field: `"subscription"` for rows served by a bridge.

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
- `/v1/responses` requests are logged with `client_format = "openai-responses"`; errors use the
  OpenAI error body, and a mid-stream upstream error ends the stream with `response.failed`.
  Hosted tools that were dropped are named in the `x-9aihub-warning` response header.
- Upstream error text stored in `requests.error`/`route_reason` and account health is capped at
  300 characters per upstream message and redacted (`sk-…`, `AIza…`, long token-like strings).

## Viewer API (read-only)

`/view/api/*` serves the shared, read-only dashboard ([remote-dashboard.md](remote-dashboard.md)).
Auth: `Authorization: Bearer sk-hub-view-…` (the admin token and the proxy key get `401`; `403`
while sharing is off). Unlike `/api/*`, it accepts requests through tunnels and reverse proxies. It
is rate-limited per token (burst 120, 2 requests/s, `429` + `Retry-After`), and failed attempts share
one bucket. Responses carry `Cache-Control: no-store`. Only `GET` is allowed; other methods get `405`
and unknown paths `404`.

| Path | Response |
|---|---|
| /view/api/status | `{version, role: "viewer", uptime_s, default_profile, squeeze_enabled}`: no host, port, base URL, secrets backend or key |
| /view/api/stats?range=… | same as `/api/stats` |
| /view/api/usage/breakdown?range=…&by=… | same as `/api/usage/breakdown` |
| /view/api/topology?window=… | same as `/api/topology` |
| /view/api/requests?limit=… | `RequestLog[]` with `account_id: null`, `error` replaced by `"request failed (details are hidden in view-only mode)"`, and `route_reason` cut before failure details (empty for failed rows) |
| /view/api/providers | `ProviderView[]` for providers **with accounts** only, `base_url: ""`, accounts without `base_url`, `health.last_error` removed |
| /view/api/events | SSE: `request` (redacted as above), `flow` (unchanged; metadata only), `health` (without `last_error`) |

Integration tests in `crates/hub-server/tests/viewer.rs` serialise every viewer response and the
SSE stream, then check that none of them contains the proxy key, the admin token, a provider key,
base-URL credentials, prompt or response text, or upstream error text.
