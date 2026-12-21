# Security: remote access, accounts and hub keys (ADR-008, 2026-12-21)

Principle added: **nothing on the public host name is anonymous.** The dashboard needs an account
session. `/v1` needs a hub key. Local behaviour is unchanged.

## Threats → controls → tests

Tests named here live in `crates/hub-server/tests/remote_access.rs` unless another file is given.

| Threat | Control | Test |
|---|---|---|
| Anonymous access via the tunnel | Requests with forwarding headers, or on the public host name, are classed public. `/api` then needs a session, `/v1` a hub key, `/health` returns 401, and `/view` returns 403 | `auth_matrix_local_vs_public`; `tests/viewer.rs::tunnel_hosts_pass_the_allowlist_only_while_public_access_is_on`, `viewer_link_is_local_only_tunnels_need_login` |
| Admin token or owner proxy key used remotely | Admin token: loopback, non-proxied only (403 when public). Proxy key: 401 when public unless `allow_owner_key` | `auth_matrix_local_vs_public`; `tests/proxy.rs::admin_api_rejects_forwarded_requests` |
| Public host still served after "off" | The allowlist accepts public names only while `public.enabled`; otherwise 421 | `public_host_only_while_enabled`; `auth.rs::host_allowlist` |
| Password guessing | argon2id. Per-IP bucket (burst 10, 1/6 s). Account lockout after 5 failures (30 s, doubling, max 1 h). Dummy-hash verify for unknown users | `login_rate_limit_and_lockout`; `crypto.rs::passwords` |
| TOTP bypass or replay | RFC 6238 SHA-1, ±1 step. The last step is stored, so codes can't be reused. A challenge lasts 5 min and allows 5 tries | `totp_login_flow`; `crypto.rs::rfc6238_vectors` |
| Session theft or persistence | `__Host-` cookie (`Secure`, `HttpOnly`, `SameSite=Strict`), SHA-256 at rest, 12 h idle / 7 d absolute. Disable and password change delete all of the user's sessions | `sessions_end_on_disable_and_password_reset`; `auth.rs::cookies_and_csrf` |
| CSRF | Unsafe cookie requests (`/api`, `/v1`, `/auth/logout`) need `X-CSRF-Token`, compared in constant time; a present `Origin` must equal `Host` | `csrf_is_required_for_cookie_writes`; `auth.rs::cookies_and_csrf` |
| Basic-user escalation | Non-owner sessions reach only `/api/me*`. Chat keys must belong to the user | `basic_user_cannot_call_any_write_admin_endpoint` (every write route), `browser_chat_uses_a_session_and_one_of_the_users_keys` |
| Hub key abuse | Token/USD/day/month caps, rpm, model globs, expiry; revocation read from the DB per request. 429/403 in all 3 wire formats with the limit and reset time | `key_limits_in_every_wire_format` (each limit × OpenAI Chat, Anthropic, Responses; expired + revoked) |
| Concurrency overshoot | Reserve estimate before forwarding, settle on finish/drop | `concurrent_requests_cannot_overshoot_a_token_limit` (30 parallel, limit 100 → ≤ 6 succeed) |
| Secret disclosure | No response carries password hashes, key hashes, TOTP seeds, session tokens, the CF API token or the tunnel token; keys are shown once | `no_api_response_leaks_hashes_or_tokens` |
| Tunnel token on argv | Passed in `TUNNEL_TOKEN` | `cloudflare_setup_and_teardown_against_mock_api` (fake cloudflared asserts env, not argv) |
| Spoofed IP in the audit log | `CF-Connecting-IP` is trusted only from a loopback peer | `auth.rs::client_ip_trusts_cf_header_only_from_loopback`, `audit_log_records_remote_actions_with_trusted_ip` |
| Missing accountability | Audit of login, failed login, logout, key, user and config changes, public on/off and token changes | `audit_log_records_remote_actions_with_trusted_ip`; `audit.rs::actions` |
| CF setup half-done | Rollback on failure; teardown deletes DNS then tunnel (cleaning connections) | `cloudflare_setup_and_teardown_against_mock_api`, `quick_tunnel_records_its_host` |
| Data loss on upgrade | v2→v3 migration keeps rows and adds tables | `hub-store` `migration_v2_to_v3_keeps_data_and_adds_tables` |
| Owner lockout | `9aihub user reset-password <owner> --reset-totp` (needs local file access) | `cli` `owner_recovery_resets_password_lockout_and_sessions` |

## Residual risk (accepted)

- USD caps can overshoot by the cost of requests already in flight. Token caps are reserved up front.
- With public access on, the owner is a high-value account. 2FA is recommended, not enforced.
- Usage metadata of all users is visible to the owner. Basic users see only their own keys, and
  their recent rows are redacted.
- Cloudflare terminates TLS and can see traffic. This is inherent to the tunnel choice. Cloudflare
  Access is documented as an optional extra layer.
- Verified only from docs: the Cloudflare API endpoint shapes (MCP OpenAPI search and
  developers.cloudflare.com). There was no live Cloudflare or `cloudflared` run.
