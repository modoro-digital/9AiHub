# ADR-010: Server mode — run 9AIHub on a VPS as a company API hub

**Status:** Accepted · **Date:** 2026-12-22 · **Feature:** v0.3-server-mode
**Author:** 10x-Team (Architect + Security + DevOps + SDE)
**Builds on:** ADR-005 (secrets), ADR-008 (accounts, hub keys, public requests), ADR-009 (CLI Bridge)

## Context
Companies want one hub for everybody: the owner (admin) puts company-purchased provider API keys
into a 9AIHub on a Linux VPS, then hands employees basic accounts and their own `sk-hub-u-…` keys
with token/USD/rpm/model/expiry limits. ADR-008 already gives us accounts, sessions (argon2id,
TOTP, CSRF, `__Host-` cookies), hub keys, the audit log and a "public request" class. What is
missing for a VPS:

- The only way to be "public" today is a Cloudflare tunnel started by the desktop hub. A VPS sits
  behind an ordinary TLS-terminating reverse proxy (Caddy, nginx, Traefik) on the same host or in
  the same Docker network.
- The local/public classification trusts "loopback peer without forwarding headers". A reverse
  proxy that does not add forwarding headers (nginx's default `proxy_pass`) would make internet
  traffic look local, and local requests get the admin token, the owner proxy key and the CLI Bridge.
- Behind Docker the TCP peer is the proxy container, so per-IP sign-in throttling and the audit log
  see one IP for everybody unless forwarding headers are trusted, but they must only be trusted
  from the proxy.
- Headless Linux and containers have no OS keychain, so provider keys would land in a plaintext
  0600 `secrets.json`.
- There is no image, compose file, systemd unit or install guide.

## Decision

### 1. One switch: server mode
`9aihub serve --server --public-url https://hub.example.com`, or `[server] enabled = true` +
`public_url` in `config.toml`, or `NINEAIHUB_SERVER=1` + `NINEAIHUB_PUBLIC_URL` (containers).
Flags and env override the file for this run and are never written back.

`public_url` is required (an `https://` URL; plain `http://` only for `localhost` tests), so the hub
knows its one public host name and that browsers use TLS.

### 2. Every HTTP request is public
In server mode the request classifier from ADR-008 returns **public for every request**, whatever
the peer, headers or `Host`. There is no "local" HTTP class on a server, so we do not depend on the
reverse proxy adding forwarding headers. Consequences, all from the existing public path:

| Surface | Server mode |
|---|---|
| Static SPA shell, `/auth/*` | anonymous (no data), sign-in rate-limited |
| `/api/*` | owner session (+ TOTP if enrolled); basic session → `/api/me/*` only; **admin token refused** |
| `/v1/*` | hub keys or session + key id; owner proxy key only if `public.allow_owner_key = true` |
| `/view/*` | 403 |
| `/health` | `{"status":"ok"}` only to a direct loopback request (container healthcheck); otherwise 401 |

The only exception is `/health` for a TCP peer on loopback **with no forwarding headers and a
loopback `Host`**: it reveals nothing but liveness and the version and is what `HEALTHCHECK` and
systemd watchers need.

Management from the shell uses the database directly, as ADR-008 already does for
`9aihub user …` and `9aihub key …` (`docker exec 9aihub 9aihub user add admin --owner`). CLI
commands that need the admin API (`status`, `public`, `share`, `bridge`) say they are not
available in server mode instead of trying the admin token.

### 3. Local-only features are off
- **CLI Bridge** (ADR-009) — consumer subscriptions are personal; sharing them breaks vendor terms.
  In server mode no bridge account is ever offered to the router (even if `[bridges.*]` says
  enabled), the proxy's "local" origin is never set, and `/api/bridges*` answers 403.
- **Cloudflare tunnel / quick tunnel / viewer links** — the reverse proxy is the public entrance.
  `cloudflared` is not started, `/api/public/{setup,quick,start}` and `/api/share` writes answer 409.
- **Client connect** (`/api/clients/*/connect|disconnect`) would edit files on the server: 409.

### 4. Host allowlist, TLS and cookies
The `public_url` host always passes the `Host` allowlist in server mode (other names still get 421).
Because every request is public and `public_url` is `https://`, session cookies are always
`__Host-9aihub_session; Secure; HttpOnly; SameSite=Strict; Path=/`; we never derive "is HTTPS" from
an untrusted `X-Forwarded-Proto`. CSRF still compares `Origin` with `Host` (Caddy/nginx pass `Host`
through).

### 5. Trusted proxies and the client IP
`[server] trusted_proxies` / `NINEAIHUB_TRUSTED_PROXIES`: IPs or CIDRs (default: loopback only).
The client IP (audit log, per-IP sign-in throttle) is the peer address unless the peer is a trusted
proxy; then the right-most address in `X-Forwarded-For` that is not itself a trusted proxy (or
`CF-Connecting-IP`/`X-Real-IP` when XFF is absent). A forged `X-Forwarded-For` from anybody else is
ignored. Trust affects only the reported IP, never authorisation.

### 6. Encrypted secrets at rest
When `NINEAIHUB_SECRETS_KEY` (64 hex chars or base64 of 32 bytes) or `NINEAIHUB_SECRETS_KEY_FILE`
is set, provider keys, TOTP seeds and other secrets are stored in `secrets.json` encrypted with
**XChaCha20-Poly1305** (random 192-bit nonce per entry, the secret id as associated data so entries
cannot be swapped, plus a key-check entry so a wrong key fails loudly instead of overwriting). An
existing plaintext `secrets.json` is migrated on the first write. Without a key an encrypted file
is never read as plaintext or overwritten — the hub refuses with a message naming the variables.
**Server mode requires the key** and always uses this backend (no keychain probing on servers).
The key lives outside the data volume (Docker secret / `/etc/9aihub/secrets.key`, 0400), so a copied
volume or backup alone does not reveal provider keys.

### 7. Binding
Default bind stays `127.0.0.1` (systemd + Caddy on the same host). Binding a non-loopback address
in server mode needs no `NINEAIHUB_ALLOW_REMOTE`, because no request gets local privileges; the
container binds `0.0.0.0` inside its private network and only Caddy publishes 80/443.

### 8. First-run bootstrap
No unauthenticated web setup page. When no owner exists the hub logs a banner with the exact
command (`9aihub user add <name> --owner`, or `docker compose exec 9aihub 9aihub user add …`).
The dashboard shows the sign-in screen only.

### 9. Packaging
Multi-stage `Dockerfile` (Node builds the dashboard → Rust builds `nineaihub --features embed-ui`
→ slim Debian runtime, non-root `9aihub` user, `/data` volume, `HEALTHCHECK` via
`9aihub healthcheck`). `deploy/docker-compose.yml` with Caddy (automatic HTTPS) and a fixed
internal subnet for `trusted_proxies`; `deploy/9aihub.service` (systemd, hardening options) for
non-Docker installs; a release job pushes a multi-arch (amd64/arm64) image to `ghcr.io`.

## Alternatives considered
| Alternative | Pros | Cons | Why not |
|---|---|---|---|
| Keep ADR-008 classification (local = loopback, no forwarding headers) | No new rule | A reverse proxy without forwarding headers turns internet traffic into "local": admin token, owner key, CLI Bridge | Depends on proxy config; secure default must not |
| Allow the admin token on the server | CLI `status` etc. keep working | One static secret, no 2FA, no per-person revocation over the internet (rejected in ADR-007/008) | Owner signs in; CLI uses the DB |
| Unauthenticated first-run web setup | Friendly | Whoever reaches the URL first becomes owner | `docker exec` bootstrap |
| Trust `X-Forwarded-Proto` for cookies | Generic | Spoofable by anyone if not proxy-gated | `public_url` scheme decides |
| AES-256-GCM | Common | 96-bit random nonces need care at volume | XChaCha20 random 192-bit nonce is misuse-resistant |
| Derive the key from a passphrase (argon2) | Human-memorable | Slow start, weak passphrases | Random 32-byte key file |
| Secret Service / keychain on the server | No key to manage | Needs a desktop session/D-Bus; unavailable in containers | Encrypted file with external key |
| Separate "server" binary | Smaller surface | Two builds, drift | Same binary, one mode switch |

## Consequences
- Positive: one-command VPS install (compose + Caddy), secure by default, reuses every ADR-008
  control; provider keys encrypted at rest; per-user audit IPs behind proxies.
- Negative: the operator must keep the secrets key safe (losing it = re-enter provider keys);
  `9aihub status`/`public`/`bridge` are unavailable in server mode; desktop-only features hidden.
- Config gains `[server]`; the dashboard shows a **Server** badge and hides CLI Bridge, tunnel and
  viewer-link controls.

## Threat model additions
| Threat | Mitigation | Test |
|---|---|---|
| Proxy without forwarding headers makes traffic local | Server mode: every request public | `server_mode_auth_matrix` |
| Admin token over the internet | Refused in server mode, even from loopback | `server_mode_auth_matrix` |
| Shared consumer subscription via CLI Bridge | No bridge accounts, `/api/bridges` 403, origin never local | `server_mode_auth_matrix`, `server_mode_has_no_bridge_accounts` |
| Spoofed `X-Forwarded-For` to dodge throttling / forge audit IP | XFF honoured only from `trusted_proxies` | `client_ip_trusts_forwarded_only_from_trusted_proxies`, matrix |
| Stolen data volume / backup | Secrets encrypted with a key kept outside the volume | `encrypted_secrets_round_trip`, `encrypted_file_is_not_plaintext` |
| Wrong/missing key overwrites secrets | Key check + refuse to read/write encrypted file without the key | `wrong_key_is_refused_and_file_untouched` |
| Owner bootstrap race on a fresh server | No web setup; CLI only | docs |
