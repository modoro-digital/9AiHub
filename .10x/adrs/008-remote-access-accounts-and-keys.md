# ADR-008: Remote access through Cloudflare, accounts, and hub-issued API keys

**Status:** Accepted (owner requirements 2026-12-21) · **Date:** 2026-12-21 · **Feature:** v0.3-remote-accounts
**Author:** 10x-Team (Architect + Security + DBA + SDE)
**Supersedes in part:** ADR-007 §3 (tunnel hosts serving the anonymous viewer)

## Context
The owner wants to reach the hub from anywhere through their own domain, and to hand other people
basic accounts and `/v1` API keys with token limits. Today:
- `/api/*` (admin) is loopback-only and refuses proxied requests.
- `/v1/*` accepts one owner proxy key (`sk-hub-…`) that is copied into local tool configs.
- A tunnel hostname (`view_hosts`) serves the static UI and the read-only `/view/api/*` to anyone
  who holds the viewer link. On a public hostname that is anonymous access by link.

New requirements (decided by the owner):
1. In-app Cloudflare setup: API token → zone → subdomain → named Tunnel + proxied CNAME, the hub runs
   `cloudflared` with the tunnel token (detected on PATH, never bundled). Without a domain, a quick
   `trycloudflare.com` tunnel. Public access is off by default, visibly indicated, one-click stoppable.
2. On a public hostname nothing is anonymous: every data surface needs a login or a hub-issued key.
3. Accounts: one owner (admin, argon2id password, optional TOTP) and basic users (own usage, Chat).
4. Hub-issued `/v1` keys (`sk-hub-u-…`) with daily/monthly token limits, optional USD caps, rpm,
   model allowlist and expiry; 429/403 in the client's wire format.
5. Over the public hostname `/v1` takes only hub keys (owner key only if explicitly allowed), `/api`
   only an owner session; remote actions are audited.

## Decision

### 1. Request classes
Every request is classified once in the auth middleware:
- **Local**: the TCP peer is loopback (or the configured LAN bind address), the `Host` is a local or
  configured name, and there are **no** forwarding headers (`Forwarded`, `X-Forwarded-*`,
  `X-Real-IP`, `CF-Connecting-IP`, `CF-Ray`).
- **Public**: anything else. That covers every request that came through `cloudflared` (it always adds
  `CF-Connecting-IP`/`X-Forwarded-For`), any reverse proxy, and any request whose `Host` is the public
  hostname or a quick-tunnel host.

| Surface | Local | Public |
|---|---|---|
| Static SPA shell (`/`, `/assets/*`) | anonymous | anonymous (contains no data) |
| `/auth/*` (login, TOTP step, logout, session) | yes | yes, rate-limited |
| `/health` | anonymous | 401 |
| `/api/*` | admin token (loopback, as today) **or** session cookie | **owner session only**; admin token refused |
| `/api/me/*` | any session | any session |
| `/view/api/*` | viewer token (as today) | **403**: the anonymous viewer link is local/LAN only |
| `/v1/*` | owner proxy key (as today), hub key, session + key id (Chat) | hub key, session + key id; owner proxy key only if `public.allow_owner_key = true` |

Basic-user sessions reach only `/api/me/*` (read own keys/usage/models, change own password and TOTP).
Every other `/api` route returns 403 for them, for every method.

**Host allowlist.** The public hostname and the quick-tunnel host (the former `view_hosts`) pass the
`Host` allowlist only while `public.enabled = true`. Turning public access off makes the hub answer
421 to them immediately, even if `cloudflared` were still running.

**Viewer token decision.** The `/view` token stays for local/LAN use only (direct, unproxied
requests). Through any tunnel it is refused; remote people get a basic account instead. This replaces
ADR-007's "viewer over tunnel" behaviour.

### 2. Accounts and sessions
- `users` table: `owner` (exactly one) or `user`; argon2id PHC hash (crate `argon2`, OWASP defaults
  m=19 MiB, t=2, p=1); optional TOTP (RFC 6238, SHA-1, 6 digits, 30 s, ±1 step, replay-protected by
  storing the last accepted step). The TOTP seed lives in the OS secret store (ADR-005), not SQLite.
- The owner is created at first public-access setup (UI or `9aihub public setup`) or with
  `9aihub user add <name> --owner`. Recovery for a locked-out owner: local CLI
  `9aihub user reset-password owner` (works with or without the server running; also clears lockout,
  TOTP if `--reset-totp`, and all sessions).
- Sessions: 256-bit random token in a cookie; only its SHA-256 is stored (`sessions` table). Cookie
  `__Host-9aihub_session` with `Secure; HttpOnly; SameSite=Strict; Path=/` on HTTPS (public), and
  `9aihub_session` (`HttpOnly; SameSite=Strict`) on plain-http localhost. Idle timeout 12 h,
  absolute lifetime 7 days. Logout, password reset, disable and delete revoke sessions.
- **CSRF**: each session has its own random CSRF token, returned by `GET /auth/session`. Every
  state-changing request authenticated by cookie must send `X-CSRF-Token` (constant-time compare);
  if an `Origin` header is present it must match the request `Host`. Bearer-token requests are not
  cookie-authenticated and need no CSRF token.
- **Login throttling**: per client-IP token bucket (burst 10, 1 per 6 s) plus per-account lockout
  with exponential backoff (after 5 consecutive failures: 30 s, doubling, max 1 h). Unknown users
  still run one argon2 verification against a dummy hash so timing does not reveal usernames. All
  secret comparisons are constant time.
- Login with TOTP is two-step: the password step returns a short-lived (5 min, 5 tries) challenge;
  the code step issues the session.

### 3. Hub-issued keys
- Format `sk-hub-u-` + 40 alphanumerics (~238 bits). Stored only as SHA-256 hex (high-entropy
  tokens make a slow KDF unnecessary) plus a display prefix. Shown once at creation.
- Owned by a user or standalone; created only by the owner.
- Limits (all optional): `daily_tokens`, `monthly_tokens` (input + output), `daily_usd`,
  `monthly_usd`, `rpm`, `models` (glob list, `*` wildcard, matched against the requested model, e.g.
  `hub/*`, `anthropic/claude-*`), `expires_at`. Day/month are the hub's local calendar day/month, like
  tier budgets.
- **Enforcement point**: after the request is decoded (model and size known) and before routing or
  any upstream call, in `proxy::handle`. Errors use the existing wire-format encoders
  (`hub_translate::encode_error`), so OpenAI, Anthropic and Responses clients each get their native
  error shape. Limits → **429** with `Retry-After` and a message naming the limit and its reset time;
  model not allowed, expired, revoked, owner disabled → **403**.
- **Counters: in memory, seeded from an indexed rollup.** A `key_usage_hourly` rollup (maintained by
  an insert trigger on `requests`, which gains a `key_id` column) is the durable record. At startup
  and on day/month rollover the in-memory per-key counters are seeded from it (≤ 24×31 rows per key).
  Per-request checks touch only memory (one mutex, O(1)). Revocation and limit edits are read from
  SQLite per request (key lookup by unique hash index, ~µs), so CLI edits apply instantly even while
  the server runs.
  *Why not derive from the request log per request?* A `SUM` over a month of a busy key's rows on
  every request costs milliseconds and contends with log writes. *Why not in-memory only?* Restarts
  would reset limits.
- **Concurrency**: before dispatch each request **reserves** an estimate
  (`approx_input_tokens + min(max_tokens or 1024, 32k)`); the check is
  `used + reserved + estimate > limit`. When the request finishes (any path, including client
  disconnect, via the existing `Ctx` drop guard) the reservation is released and real usage added.
  Overshoot is therefore bounded by the estimation error of requests in flight, not by the number of
  concurrent requests. USD caps are checked against `used + 0` (cost is unknown before routing), so
  USD overshoot is bounded by the cost of requests already in flight; documented.
- RPM: per-key sliding 60 s window.

### 4. Cloudflare
- Endpoints (verified against the Cloudflare OpenAPI schema; see `crates/hub-server/src/cloudflare.rs`):
  `GET /zones`, `POST /accounts/{account_id}/cfd_tunnel` (`config_src: "cloudflare"`),
  `PUT /accounts/{account_id}/cfd_tunnel/{tunnel_id}/configurations` (ingress → `http://127.0.0.1:<port>`
  then `http_status:404`), `POST /zones/{zone_id}/dns_records` (proxied CNAME →
  `<tunnel_id>.cfargotunnel.com`), `GET …/cfd_tunnel/{tunnel_id}/token`; teardown
  `DELETE /zones/{zone_id}/dns_records/{id}`, `DELETE …/cfd_tunnel/{tunnel_id}/connections`,
  `DELETE …/cfd_tunnel/{tunnel_id}`. Base URL is injectable for tests (mock server).
- The CF API token (scope: **Account › Cloudflare Tunnel › Edit** and **Zone › DNS › Edit** on one
  zone, plus Zone › Zone › Read for the picker) and the tunnel token are stored in the secret store
  (keychain / 0600 file), never in `config.toml`, never returned by any API.
- The server spawns `cloudflared tunnel --no-autoupdate run` with the tunnel token in `TUNNEL_TOKEN`
  (not argv, so it is not visible in `ps`), supervises it and kills it on stop/shutdown. Quick mode
  runs `cloudflared tunnel --url http://127.0.0.1:<port>` and records the printed trycloudflare host.
- Cloudflare Access is optional and only documented (`docs/remote-access.md`) as an extra layer in
  front of the hostname.

### 5. Audit log
`audit_log(ts_ms, actor, ip, action, target, detail, ok)`. Written for: login ok/failed/locked,
logout, TOTP changes, user create/update/disable/delete/password reset, key create/update/revoke,
every state-changing `/api` call (config, providers, profiles, settings, clients), public access
on/off/setup/teardown, and CLI actions (`actor = cli`). The client IP is taken from
`CF-Connecting-IP` only when the TCP peer is loopback (i.e. `cloudflared` on this machine);
otherwise the peer address is used. Owner-only `GET /api/audit`.

## Alternatives considered
| Alternative | Pros | Cons | Why not |
|---|---|---|---|
| Cloudflare Access as the only auth (no hub accounts) | No password code in the hub; SSO | Requires a Zero Trust setup; no per-user API keys or limits; `/v1` clients cannot do Access login flows | Kept as an optional extra layer |
| Allow the admin token over the tunnel | Trivial | One leaked token = provider keys and spend; no 2FA, no per-person revocation | Same blast-radius argument as ADR-007 |
| JWT stateless sessions | No session table | Cannot revoke on logout/disable/reset without a denylist | Revocation is a hard requirement |
| Derive key usage per request from `requests` | Single source of truth | O(rows) per request, lock contention | Rollup + memory counters are O(1) |
| Argon2 for API key hashes | Uniform | ~20 ms per `/v1` request; pointless for 238-bit random tokens | SHA-256 is sufficient for high-entropy secrets |
| Bundle/download `cloudflared` | One click | Supply-chain and update burden, licence/notarisation | Detect on PATH, print install hints |

## Consequences
- Positive: reach the hub from anywhere with login + optional 2FA; give friends/teammates limited,
  revocable keys; per-key usage visible; every remote action is audited.
- Negative: a password/session subsystem to maintain; more auth paths to test (a matrix test covers
  them); schema v3.
- Behaviour change: viewer links no longer work through tunnels (login instead); `9aihub share
  --tunnel cloudflare` now turns on quick public access and requires an owner account.

## Threat model (risks and mitigations)
| Threat | Mitigation | Test |
|---|---|---|
| Credential stuffing / password guessing | argon2id; per-IP bucket; per-account exponential lockout; dummy-hash timing for unknown users; optional TOTP; audit of failures | `login_rate_limit_and_lockout` |
| Stolen session cookie | HttpOnly + Secure + SameSite=Strict + `__Host-`; idle 12 h / absolute 7 d; logout/disable/reset revoke; stored hashed | `sessions_end_on_disable_and_password_reset`, `no_api_response_leaks_hashes_or_tokens` |
| Stolen hub key | Per-key limits cap damage; immediate revoke (DB read per request); expiry; model allowlist; usage visible per key; stored hashed | `key_limits_in_every_wire_format` (incl. expiry/revoke), `concurrent_requests_cannot_overshoot_a_token_limit` |
| Stolen owner proxy key | Refused on public host unless the owner opts in | `auth_matrix_local_vs_public` |
| Tunnel misconfiguration (ingress to wrong port, stray hostname) | Ingress is generated (exact hostname → `127.0.0.1:<port>`, catch-all 404); Host allowlist gated by `public.enabled`; tunnel requests are always classed public (forwarding headers) so they never get local privileges | `auth_matrix_local_vs_public`, `public_host_only_while_enabled` |
| Leaked Cloudflare API token | Stored in secret store, never returned; documented minimal scope (Tunnel:Edit + DNS:Edit on one zone); one-click "remove token"; can be revoked in the CF dashboard | `cloudflare_setup_and_teardown_against_mock_api`, `no_api_response_leaks_hashes_or_tokens` |
| DNS rebinding | Host allowlist on every route; public names only while enabled; SameSite=Strict cookies are bound to the public name | `host_allowlist`, `public_host_only_while_enabled` |
| CSRF | SameSite=Strict + per-session CSRF header + Origin check on state-changing cookie requests | `csrf_is_required_for_cookie_writes` |
| IP spoofing in audit | `CF-Connecting-IP` honoured only from a loopback peer | `client_ip_trusts_cf_header_only_from_loopback`, `audit_log_records_remote_actions_with_trusted_ip` |
| Owner locked out (lost password/TOTP) | `9aihub user reset-password owner [--reset-totp]` on the hub machine (local file access = owner) | CLI unit test |
| Basic user escalation | Role check on every `/api` route; `/api/me/*` is the only basic surface | `basic_user_cannot_call_any_write_admin_endpoint` |
| Secret leakage in responses | No API serialises password hashes, key hashes, TOTP seeds, session tokens or CF tokens | `no_api_response_leaks_hashes_or_tokens` |
