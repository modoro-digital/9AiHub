# Admin API (local, used by the desktop app)

Base: `http://127.0.0.1:31391`. Every `/api/*` route requires `Authorization: Bearer <api_key>`
(the same local key clients use). JSON in/out. Errors: `{"error": "message"}` with 4xx/5xx.

Types mirror Rust structs in `hub-store` (RequestLog, Stats, DailyPoint, Account), `hub-router`
(Profile, Tier, AccountHealth) and `hub-connect` (ClientInfo, ConnectReport). Field names are snake_case.

| Method | Path | Body | Response |
|---|---|---|---|
| GET | /api/status | – | `{version, host, port, base_url, uptime_s, default_profile, squeeze_enabled, secrets_backend}` |
| GET | /api/stats?range=today\|7d\|30d | – | `{range, stats: Stats, series: DailyPoint[]}` |
| GET | /api/requests?limit=100 | – | `RequestLog[]` newest first |
| GET | /api/events | – | SSE: `event: request` data RequestLog; `event: health` data AccountHealth[] (every 5s) |
| GET | /api/providers | – | `ProviderView[]` = `{id,name,wire,base_url,tier,key_url,docs,auth_kind,open_catalog,models:ModelInfo[],accounts:AccountView[]}`; `AccountView = Account & {health: AccountHealth}` |
| POST | /api/providers/{id}/accounts | `{label, api_key?, base_url?}` | `Account` (201) |
| PATCH | /api/accounts/{id} | `{label?, enabled?, base_url?, api_key?}` | `Account` |
| DELETE | /api/accounts/{id} | – | 204 |
| POST | /api/accounts/{id}/test | `{model?}` | `{ok, latency_ms, model, error?}` |
| GET | /api/profiles | – | `{default_profile, profiles: Profile[]}` |
| PUT | /api/profiles | `{default_profile, profiles: Profile[]}` | same |
| GET | /api/settings | – | `{squeeze: SqueezeConfig, retention_days, model_map}` |
| PUT | /api/settings | same shape | same |
| GET | /api/clients | – | `ClientInfo[]` |
| POST | /api/clients/{id}/connect | – | `ConnectReport` |
| POST | /api/clients/{id}/disconnect | – | `ConnectReport` |
| GET | /api/models | – | flat `[{id: "provider/model", provider, context, input_per_mtok, output_per_mtok, available}]` plus `hub/<profile>` entries |

Proxy endpoints (clients): `POST /v1/chat/completions` (OpenAI), `POST /v1/messages` (Anthropic),
`GET /v1/models`, `GET /health` (no auth). Clients authenticate with `Authorization: Bearer` or `x-api-key`.
