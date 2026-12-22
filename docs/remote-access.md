# Remote access: your own domain, accounts and hub keys

9AIHub can be reached from anywhere at a host name on your own domain, for example
`https://hub.example.com`, through a [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/).
Nothing on that host name is anonymous:

- the **dashboard** needs an account: the owner, or a basic account you create;
- the **API** (`/v1/*`) needs a **hub key** (`sk-hub-u-…`) with its own limits.

Public access is **off by default**. The design is described in
[ADR-008](../.10x/adrs/008-remote-access-accounts-and-keys.md).

Running the hub on a server for a whole team instead? See [server-mode.md](server-mode.md): the
same accounts and hub keys behind your own reverse proxy, with no tunnel.

## Before you start

1. **Install `cloudflared` yourself.** 9AIHub runs it but never bundles or downloads it.
   - macOS: `brew install cloudflared`
   - Windows: `winget install --id Cloudflare.cloudflared`
   - Linux: see [Cloudflare's downloads page](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/)

   If it isn't on your `PATH`, the hub shows these hints and doesn't start the tunnel.
2. **Create a Cloudflare API token** at
   [dash.cloudflare.com › My Profile › API Tokens](https://dash.cloudflare.com/profile/api-tokens) →
   *Create custom token*. Give it these permissions, limited to the account and the one zone you will use:

   | Scope | Permission | Used for |
   |---|---|---|
   | Account | **Cloudflare Tunnel › Edit** | create the named tunnel, its ingress rule, and fetch its run token; delete it on teardown |
   | Zone | **DNS › Edit** | create the proxied `CNAME hub → <tunnel-id>.cfargotunnel.com`; delete it on teardown |
   | Zone | **Zone › Read** | the zone picker |

   The hub keeps the token in the system keychain (secret `cloudflare-api-token`), or in the 0600
   secrets file when no keychain is available. It is never returned by any API. You can remove it at
   any time; the running tunnel keeps working without it.

## Turn it on

### In the dashboard

Go to **Settings › Public access**:

1. Paste the API token and click **Verify**. The hub lists the zones it can see.
2. Pick the zone and a subdomain (`hub` by default), for example `hub.example.com`.
3. The first time, create the **owner account** (username and a password of 10+ characters).
4. Click **Turn on public access**.

The hub then:

1. creates a named tunnel (`config_src: cloudflare`) with one ingress rule
   `hub.example.com → http://127.0.0.1:<port>` and a final `http_status:404`;
2. creates a proxied `CNAME` for the host name pointing at `<tunnel-id>.cfargotunnel.com`;
3. stores the tunnel's run token in the keychain (`cloudflare-tunnel-token`);
4. starts `cloudflared tunnel --no-autoupdate run`, with the token passed in the `TUNNEL_TOKEN`
   environment variable. It is never placed on the command line, where other local users could read it.

If any step fails, the steps already done are undone. The card shows the state, the URL, and a
**Public** badge in the header while the hub is reachable. Next, turn on two-step verification
under **My account**.

- **Stop**: one click turns public access off. The public host name stops being served at once,
  even before `cloudflared` exits.
- **Start again**: restarts the saved tunnel.
- **Stop & delete tunnel**: also deletes the DNS record and the tunnel in Cloudflare.
- **Remove token**: forgets the API token.

The hub starts the tunnel again on its next start while public access is on.

### No domain? Quick tunnel

**Quick tunnel (trycloudflare.com)** in the same card, or `9aihub public setup --quick`, or
`9aihub share --tunnel cloudflare`, runs `cloudflared tunnel --url …`. You get a random
`https://….trycloudflare.com` address that changes on every start. It needs no Cloudflare account
or token, and the same rule applies: sign in or use a hub key.

### From the command line

The hub must be running (`9aihub serve`) for these commands:

```sh
# Owner account (the password is read without echo; or pass --password-stdin)
9aihub user add owner --owner

# Named tunnel on your zone (the token is read without echo, or from stdin with --token-stdin)
9aihub public setup --zone example.com --subdomain hub
9aihub public status
9aihub public stop                 # one-click off
9aihub public stop --teardown      # also delete the tunnel and DNS record
9aihub public stop --forget-token  # also remove the Cloudflare API token
```

## Accounts

| | Owner | Basic account |
|---|---|---|
| Created by | first public setup, `9aihub user add --owner`, or `POST /api/users` while no owner exists | the owner (Users page, `9aihub user add`) |
| Dashboard | everything, remotely too, after sign-in (+ 2FA) | **My usage** (own keys, limits, usage, recent requests) and **Chat** |
| Can change | everything | own password and 2FA only |
| Chat | with any of the owner's keys | with one of their own keys; its limits apply |

- **Passwords** are hashed with argon2id (19 MiB, 2 passes) and must be at least 10 characters long.
  Unknown usernames are checked against a dummy hash, so response timing doesn't reveal which accounts exist.
- **Two-step verification (TOTP)** follows RFC 6238: 6 digits, 30-second steps, ±1 step tolerance.
  A code can't be used twice. Set it up under *My account*; the owner can remove another account's 2FA.
- **Sign-in limits**: each IP gets a burst of 10 attempts, refilling at 1 every 6 seconds. After 5
  wrong passwords an account is locked for 30 seconds, and each further failure doubles the lock, up
  to 1 hour. The owner can unlock an account early. A 2FA challenge is valid for 5 minutes and allows 5 codes.
- **Sessions** use a `__Host-9aihub_session` cookie (`Secure; HttpOnly; SameSite=Strict; Path=/`).
  On plain-HTTP localhost the cookie is named `9aihub_session` and isn't `Secure`. Sessions end after
  12 hours without activity or 7 days in total. Disabling an account or changing its password ends
  all of its sessions immediately.
- **CSRF**: every unsafe request made with a session must carry the `X-CSRF-Token` returned by
  `/auth/login` or `GET /auth/session`. If an `Origin` header is present, it must match `Host`.
- **Lost the owner password?** On the hub's computer, run
  `9aihub user reset-password <owner> --reset-totp`. This edits the database directly and also clears
  the lockout and all sessions.

## Hub keys (`sk-hub-u-…`)

Create keys on the **Keys** page, with `9aihub key create`, or with `POST /api/keys`. Each key can have:

| Limit | Field | Over the limit |
|---|---|---|
| Tokens per day / month | `daily_tokens`, `monthly_tokens` | `429` + `Retry-After` |
| Spend (USD) per day / month | `daily_usd`, `monthly_usd` | `429` + `Retry-After` |
| Requests per minute | `rpm` | `429` + `Retry-After` |
| Allowed models (globs: `hub/*`, `anthropic/claude-*`) | `models` | `403` |
| Expiry | `expires_at_ms` / `expires_in_days` | `403` |

Days and months follow the hub's local time zone. The error uses the client's wire format: an
OpenAI `{"error": {"type": "rate_limit_error", "code": "rate_limit_exceeded", …}}`, or an Anthropic
`{"type": "error", "error": {"type": "rate_limit_error", …}}`. The message names the limit and when
it resets, for example:

```
daily token limit of 500000 reached for 9AIHub key 'alice · laptop' (used 500212); resets at 2026-12-22 00:00 CET (in 4h 58m)
```

- **Token limits are enforced before the request goes upstream.** Each request reserves its
  estimated size (prompt + `max_tokens`, capped at 32k), and the reservation is replaced by the real
  usage when the request ends. Concurrent requests therefore can't push a key far past its token limit.
- **Spend limits** are checked against recorded spend, because the price is known only afterwards.
  Requests already in flight can overshoot a spend cap by their own cost.
- The key is shown **once**. The hub stores only its SHA-256 hash and a short prefix for display.
- **Revoking** a key (`DELETE /api/keys/{id}`, `9aihub key revoke`) takes effect on the next request.
- Each request log records its `key_id`. Filter with `GET /api/requests?key_id=…`, see per-key totals
  in Usage › *By key* (`GET /api/usage/keys`), and see a key's recent requests from its card.
- `GET /v1/models` lists only the models a key may use.

### Using a key

```sh
# OpenAI-compatible tools
export OPENAI_BASE_URL=https://hub.example.com/v1
export OPENAI_API_KEY=sk-hub-u-…
# Anthropic-compatible tools (Claude Code etc.)
export ANTHROPIC_BASE_URL=https://hub.example.com
export ANTHROPIC_AUTH_TOKEN=sk-hub-u-…
```

## What answers on the public host name

| Path | Without credentials | With credentials |
|---|---|---|
| `/` and static assets | the sign-in screen (no data) | - |
| `/auth/login`, `/auth/login/totp`, `/auth/session`, `/auth/logout` | sign-in only | - |
| `/api/*` | `401` | owner session: everything. Basic session: `/api/me*` only (`403` elsewhere). The **admin token is refused** (`403`). |
| `/v1/*` | `401` (in the client's format) | hub keys. The owner's local proxy key only if *Accept the owner's proxy key* is on (off by default). A session needs `X-9AIHub-Key-Id`. |
| `/view/*` | `403`: view-only links are for this computer and the LAN only | - |
| `/health` | `401` | - |

A request counts as **public** when it arrives on a public host name, or when it carries any
forwarding header (`Forwarded`, `X-Forwarded-*`, `X-Real-IP`, `CF-Connecting-IP`, `CF-Ray`). The
public host name passes the Host allowlist **only while public access is on**; otherwise it gets `421`.

On this computer nothing changes: the desktop app and the admin token work as before, and the
proxy key works on `/v1/*` exactly as today.

## Audit log

The **Audit log** page (`GET /api/audit`) records the following, with time, actor, client IP and target:

- sign-ins, failed sign-ins and sign-outs;
- key create, update and revoke;
- user changes;
- configuration changes;
- public access on and off;
- Cloudflare token changes.

The CLI records its changes as actor `cli`. The client IP comes from `CF-Connecting-IP` **only when
the TCP peer is loopback** (that is, `cloudflared` on this computer). Otherwise the peer address is used,
so a remote client can't forge it. Entries are kept for 366 days.

## Optional: Cloudflare Access

For one more sign-in in front of the hub, put a
[Cloudflare Access](https://developers.cloudflare.com/cloudflare-one/applications/configure-apps/self-hosted-public-app/)
self-hosted application on `hub.example.com`, for example an email one-time PIN for your own
address. Notes:

- API clients can't complete an Access login. Either add a *Bypass* (or *Service Auth*) policy for
  the path `/v1/*`, or give each tool an Access service token
  (`CF-Access-Client-Id` / `CF-Access-Client-Secret` headers).
- 9AIHub doesn't read Access headers. Its own accounts and keys are always required.

9AIHub doesn't configure Access for you; this is documented guidance only.

## View-only links

The read-only viewer token (`sk-hub-view-…`, [remote-dashboard.md](remote-dashboard.md)) now works
**only on this computer and the local network**. On the public host name, and through any tunnel or
proxy, it gets `403`. Remote viewers should get a basic account instead.

## Threats and mitigations (summary)

| Threat | Mitigation |
|---|---|
| Password guessing | argon2id, per-IP rate limit, per-account lockout with backoff, optional TOTP |
| Stolen session cookie | `HttpOnly`, `Secure`, `SameSite=Strict`, `__Host-` prefix, idle and absolute expiry, revoked on disable or password change |
| CSRF | `SameSite=Strict` + `X-CSRF-Token` + Origin check |
| Leaked hub key | per-key limits, model allowlist, expiry, instant revoke; stored as SHA-256 only |
| Leaked admin token or proxy key | refused on the public host (proxy key only by opt-in) |
| Spoofed client IP in the audit log | `CF-Connecting-IP` trusted only from a loopback peer |
| DNS rebinding | Host allowlist; the public host name is allowed only while public access is on |
| Token on a process list | the tunnel token goes in an environment variable, not argv |

The tests that cover each row are listed in
[.10x/decisions/security/remote-accounts.md](../.10x/decisions/security/remote-accounts.md).
