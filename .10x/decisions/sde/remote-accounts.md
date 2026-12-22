# SDE: remote access, accounts and hub keys (ADR-008, 2026-12-21)

## What was built

- **Store v3** (`hub-store/src/store.rs`, `accounts.rs`).
  - Tables: `users` (a single owner via a partial unique index), `sessions` (SHA-256 id), `api_keys`
    (SHA-256 hash, flattened limits), `key_usage_hourly`, and `audit_log`.
  - `key_usage_hourly` is a rollup kept up to date by an insert trigger on `requests`.
  - `requests.key_id` and an index on it.
  - The v2→v3 migration keeps all data.
- **Server** (`hub-server`).
  - Crypto in `crypto.rs`: argon2id, a dummy hash for unknown users, and RFC 6238 TOTP with replay
    protection.
  - `auth.rs`: classifies each request as public or local, resolves the principal, checks the
    session cookie and CSRF, runs the role checks, and reads the client IP.
  - `accounts.rs`: login, TOTP, logout, session, users and `/api/me`.
  - `keys.rs`: key auth plus an in-memory limiter seeded from the rollup. Token limits use an
    estimate reservation that is settled in `Ctx::finish`. USD limits are checked against usage
    already spent. RPM is a sliding 60-second window.
  - Limit errors come back in the client's wire format.
  - `audit.rs`.
  - `cloudflare.rs`: zones, tunnel, ingress, CNAME, token and delete, with rollback.
  - `public.rs`: the `cloudflared` supervisor (`TUNNEL_TOKEN` env) and the `/api/public*` handlers.
  - `/api/usage/keys`, `/api/requests?key_id=`, and `/v1/models` filtered per key.
- **CLI**:
  - `9aihub user add|list|disable|enable|delete|reset-password`. These edit the database directly
    (audit actor `cli`), so owner recovery works without the hub running.
  - `9aihub key create|list|revoke`.
  - `9aihub public setup [--quick]|status|stop [--teardown] [--forget-token]`, through the running
    hub's admin API.
  - `share --tunnel cloudflare` now starts quick public access.
- **Web UI**:
  - Account login with a TOTP step; the token tab stays for local use.
  - Async session gate.
  - Keys page: limits form, show-once dialog, usage bars, per-key requests, revoke.
  - Users page: add, disable, password, unlock, remove 2FA, delete.
  - Audit log with filters and paging.
  - Settings › Public access: token → zone → subdomain → owner, quick tunnel, stop, teardown,
    remove token, and the owner-proxy-key opt-in.
  - Public badge in the header.
  - Usage › By key.
  - My usage for basic accounts; password and 2FA under My account.
  - Chat picks a hub key (`X-9AIHub-Key-Id`) when signed in.
  - `mockAccounts.ts` mocks every endpoint (`?login`, `?as=user`, `?as=owner`).

## Deviations

- **Filter Usage by key** is a per-key table (`/api/usage/keys`) plus a per-key request list
  (`/api/requests?key_id=`). It is not a key filter on every chart and breakdown.
- **Basic users don't get the hub-wide Overview/Live/Usage.** They see only their own data, through
  `/api/me*`.
- **View-only links work locally and on the LAN only**, as ADR-008 decided.
  - `share --tunnel tailscale` still records the tailnet name, but `tailscale serve` adds forwarding
    headers, so those requests are public. The name is served only while public access is on.
  - Behaviour change: Tailscale users now need public access and an account.
- **`/health` answers 401** on the public host.
- **Owner Chat uses a hub key, not the proxy key**, so the same code path works remotely.
- **The owner can chat only with their own or unowned keys in the UI.** The server would accept any
  key from the owner.

## Debt

- The usage rollup is insert-only. If a request row were ever replaced (ids are unique, so this is
  not expected), it would be counted twice.
- USD caps can overshoot by the cost of requests already in flight. This is documented.
- The limiter is in-process. That is fine for one hub, but it has no sharing across processes.
- The TOTP enrolment UI shows the secret and an `otpauth://` link, not a QR code (no QR dependency).
- The Audit page pages with `before=<id>` and has no date-range filter.
- The Tauri shell is not built here (no webkit). The UI was verified in mock mode only.
- `cloudflared` has not been run for real.
  - Named-tunnel setup and teardown are tested against a wiremock Cloudflare API, with a fake
    `cloudflared` script that checks `TUNNEL_TOKEN`.
  - The endpoints were checked against Cloudflare's OpenAPI spec (via the Cloudflare MCP search) and
    developers.cloudflare.com, not against a live account.

## Verification

- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: 381 passed, 5 ignored. This includes 14 in `tests/remote_access.rs`.
- `apps/desktop`: `pnpm exec tsc --noEmit`, `pnpm lint` and `pnpm build` are clean.
- Screenshots: `/mnt/project-files/screenshots/remote-*.png`, mock mode, 1440×900 @2x, plus two
  phone shots.
