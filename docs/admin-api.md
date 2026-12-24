# Admin API (used by the desktop app and the web dashboard)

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
admin token is never accepted through a tunnel. Wrong or missing token → `401`.

**Account sessions (ADR-008).** `/api/*` also accepts a signed-in account. This is the only way to
reach it on the public host name ([remote-access.md](remote-access.md)):

- The session rides on the `__Host-9aihub_session` cookie (`9aihub_session` on plain-HTTP localhost).
- Unsafe methods (`POST`, `PUT`, `PATCH`, `DELETE`) must send `X-CSRF-Token: <csrf>`. If an `Origin`
  header is present, it must match `Host`. Otherwise the request gets `403`.
- The **owner** may call everything.
- A **basic account** may call only `/api/me` and `/api/me/*`. Every other path gets `403`.
- On the public host, any bearer token on `/api/*` gets `403`. Without a session the answer is `401`.

Unsafe `/api/*` calls that succeed or fail are written to the [audit log](#audit-log).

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
| GET | /api/requests?key_id=… | – | `RequestLog[]` of one hub key (each row carries `key_id`) |
| GET | /api/usage/keys?range=… | – | `{range, rows: [{key_id, name, prefix, username, revoked, usage: KeyUsage}]}`, busiest first |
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

## Sign-in (`/auth/*`)

These routes are open on every host name, the public one included. Their responses carry
`Cache-Control: no-store`.

| Method | Path | Body | Response |
|---|---|---|---|
| POST | /auth/login | `{username, password}` | `200 {user: {id, username, role, totp_enabled}, csrf, expires_at_ms, public}` and the session cookie, **or** `200 {totp_required: true, challenge}` when 2FA is on. `401` for a wrong username or password (the same message either way). `403` for a disabled account. `429` + `Retry-After` when the per-IP limit or the account lockout applies |
| POST | /auth/login/totp | `{challenge, code}` | Same as a successful login. A challenge lasts 5 minutes and allows 5 codes; a used code is refused |
| GET | /auth/session | – | `{user, csrf, expires_at_ms, public}`, or `401` |
| POST | /auth/logout | – (needs `X-CSRF-Token`) | `204` and the cookie cleared |

## Accounts, keys, audit and public access (ADR-008)

Owner only (session or local admin token). `User = {id, username, role: "owner"|"user", disabled,
totp_enabled, created_at_ms, last_login_ms, locked_until_ms}`. Password hashes and TOTP secrets
are never returned.

| Method | Path | Body | Response |
|---|---|---|---|
| GET | /api/users | – | `(User & {keys, sessions})[]` |
| POST | /api/users | `{username, password, role?}` | `User` (201). `role: "owner"` only while no owner exists (else `409`). Usernames are 2–32 characters of `[A-Za-z0-9._-]`; passwords need 10+ characters |
| PATCH | /api/users/{id} | `{disabled?, password?, unlock?, reset_totp?}` | `User`. Disabling an account or changing its password ends its sessions; the owner can't be disabled |
| DELETE | /api/users/{id} | – | 204. Also deletes the account's sessions and keys; the owner can't be deleted |
| POST | /api/users/{id}/totp/setup | – | `{secret, uri}` (`otpauth://`) |
| POST | /api/users/{id}/totp/enable | `{code}` | `{totp_enabled: true}` |
| GET | /api/keys[?user_id=] | – | `KeyView[]` (below) |
| POST | /api/keys | `{name, user?, daily_tokens?, monthly_tokens?, daily_usd?, monthly_usd?, rpm?, models?: string[], expires_at_ms?, expires_in_days?}` | `201 {key: KeyView, token}`: `token` (`sk-hub-u-…`) is returned **only here** |
| PATCH | /api/keys/{id} | same fields; a present limit replaces the old one, and `0` clears it; `expires_at_ms: null` clears the expiry | `KeyView` |
| DELETE | /api/keys/{id} | – | `KeyView` with `status: "revoked"`. It applies from the next request |
| GET | /api/audit?limit=200&before=<id> | – | `[{id, ts_ms, actor, ip, action, target, detail, ok}]`, newest first |
| GET | /api/public | – | `PublicState` (below) |
| PATCH | /api/public | `{allow_owner_key?}` | `PublicState` |
| POST | /api/public/token | `{token}` | `{zones: Zone[]}`. Checks the token by listing zones, then stores it |
| DELETE | /api/public/token | – | `PublicState` |
| GET | /api/public/zones | – | `{zones: [{id, name, account_id, account_name}]}` (stored token) |
| POST | /api/public/setup | `{zone_id, subdomain, token?, owner?: {username, password}, allow_owner_key?}` | `PublicState`. Creates the tunnel and DNS record, then starts `cloudflared`. `409` when no owner exists and none is given |
| POST | /api/public/quick | `{owner?}` | `PublicState` (`mode: "quick"`, trycloudflare host recorded) |
| POST | /api/public/start | – | `PublicState` |
| POST | /api/public/stop | `{teardown?: bool}` | `PublicState & {teardown_errors: string[]}` |

`KeyView = {id, name, user_id, username, prefix, daily_tokens, monthly_tokens, daily_usd,
monthly_usd, rpm, models, expires_at_ms, revoked_at_ms, created_at_ms, last_used_ms,
status: "active"|"expired"|"revoked", usage: {today: KeyUsage, month: KeyUsage},
live: {reserved_tokens, in_flight, requests_last_minute}, resets: {day_ms, month_ms}}`. Here
`KeyUsage = {requests, errors, input_tokens, output_tokens, cost_usd}`.

`PublicState = {enabled, mode: "named"|"quick", hostname, zone_name, zone_id, tunnel_id,
quick_hosts, allow_owner_key, has_api_token, owner, cloudflared (path or null),
tunnel: {state: "stopped"|"starting"|"running"|"error"|"not_installed", message, url, pid, since_ms},
service}`. The Cloudflare API token and the tunnel token are never returned.

### Own account (`/api/me`, any signed-in account)

| Method | Path | Body | Response |
|---|---|---|---|
| GET | /api/me | – | `User` |
| GET | /api/me/keys | – | `KeyView[]`: own keys (all keys for the owner) |
| GET | /api/me/usage?days=30 | – | `{days, total: KeyUsage, series: [{day, usage}], recent: RequestLog[]}`. `recent` holds the last 50 requests of own keys, redacted like the viewer's |
| GET | /api/me/models | – | the `/api/models` entries that one of the account's active keys allows |
| POST | /api/me/password | `{current, new}` | `User`. Other sessions end |
| POST | /api/me/totp/setup | – | `{secret, uri}` |
| POST | /api/me/totp/enable | `{code}` | `{totp_enabled: true}` |
| POST | /api/me/totp/disable | `{current}` (password) | `{totp_enabled: false}` |

The local admin token has no account, so `/api/me*` answers `400` to it.

### Audit log

These events are recorded with the actor (`owner:<name>`, `user:<name>`, `admin-token`, `cli`,
`anonymous:<tried name>`), the client IP and the target:

- `login`, `login.failed`, `logout`;
- `key.create|update|revoke`, `user.create|update|delete|totp`, `me.password|totp`;
- `public.setup|on|off|update|token.set|token.remove`;
- `config.settings|profiles|providers|clients|share`.

The client IP comes from `CF-Connecting-IP` only when the TCP peer is loopback, and from the peer
address otherwise.

### `/v1/*` with hub keys

The proxy accepts:

- a hub key (`sk-hub-u-…`) as `Authorization: Bearer` or `x-api-key`, anywhere;
- the owner's proxy key on this computer. On the public host it is accepted only with
  `allow_owner_key`, and otherwise gets `401`;
- a session cookie plus `X-9AIHub-Key-Id: <key id>` (and `X-CSRF-Token` for `POST`), which the
  dashboard's Chat uses. A basic account may name only its own keys.

Limit errors are `429` (tokens, spend, rate; with `Retry-After`) or `403` (model not allowed,
expired, revoked), in the request's wire format, naming the limit and its reset time.
`GET /v1/models` is filtered by the key's model globs.

## Quota and combos

Quota endpoints (`/api/quota`, `/api/quota/config`, `/api/quota/refresh`, `/api/me/quota`,
`/view/api/quota`) are described in [quota.md](quota.md#api). Combo endpoints (`/api/combos`,
`/api/combos/{name}`, `/api/combos/{name}/test`) are described in [combos.md](combos.md#api-owner-only).
Decision router endpoints (`/api/decision`, `/api/decision/key`, `/api/decision/test`,
experimental) are described in [decision-router.md](decision-router.md#api-owner-only).
All writes are owner-only.

## Runaway Guard and Secret Shield

`GET /api/guard` (owner) returns the guard config, warned and blocked sessions, totals, and the
Secret Shield's config and counts by type; `POST /api/guard/{id}/resume` (owner, audited as
`guard.resume`) resumes a session. `/api/events` sends `guard` events (owner stream only). Hub keys
accept `session_tokens` and `session_usd` on `POST`/`PATCH /api/keys`. Details:
[runaway-guard.md](runaway-guard.md#api), [secret-shield.md](secret-shield.md#reporting).

## Model catalog

`GET /api/catalog` returns the signed catalog status (`source` `builtin`|`remote`, `version`,
`generated_at`, `fetched_at_ms`, `last_checked_ms`, `next_check_ms`, `last_error`, `signature_ok`,
`providers_updated`, `providers_added`, `skipped`, `auto_update`, `key_configured`, `url`).
`POST /api/catalog/refresh` checks now (`409` when this build has no signing key, `502` with the
reason when the download or a check fails; the current catalog stays). `PUT /api/catalog`
`{"auto_update": bool}` saves the daily check switch (`409` when the environment pins it).
Owner-only. Details: [catalog.md](catalog.md).

## Viewer API (read-only)

`/view/api/*` serves the shared, read-only dashboard ([remote-dashboard.md](remote-dashboard.md)).
Auth: `Authorization: Bearer sk-hub-view-…` (the admin token and the proxy key get `401`; `403`
while sharing is off). Since ADR-008 it answers only local and LAN requests: anything public (the
public host name, or any forwarding header) gets `403`. It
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
