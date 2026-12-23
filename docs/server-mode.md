# Server mode: run 9AIHub for your team on a VPS

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

In **server mode**, 9AIHub runs on a Linux server as the company's AI API hub:

- the **owner** (admin) adds the provider API keys the company pays for (Anthropic, OpenAI,
  OpenRouter, …) in the dashboard;
- each **employee** gets a basic account and their own hub key (`sk-hub-u-…`) with daily/monthly
  token and USD caps, requests per minute, allowed models and an expiry;
- everyone points their tools at `https://hub.example.com`, and every sign-in, key and setting
  change is in the **audit log**.

Accounts, hub keys and limits work as described in [remote-access.md](remote-access.md). The
design is in [ADR-010](../.10x/adrs/010-server-mode.md).

## What changes in server mode

| | Desktop / local hub | Server mode |
|---|---|---|
| Who counts as "local" | requests from this computer | **nobody**: every request is public |
| Admin API (`/api`) | admin token or sign-in | **owner sign-in only** (+ 2FA); the admin token is refused |
| `/v1` | owner proxy key, hub keys | **hub keys**; the owner proxy key only if you turn it on |
| CLI Bridge (subscriptions) | opt-in, local requests only | **off**: consumer subscriptions are personal and must not be shared |
| Cloudflare tunnel, view-only links, *Connect tools* | available | off (the reverse proxy is the entrance) |
| Provider keys at rest | OS keychain or 0600 file | **encrypted file** (XChaCha20-Poly1305, key outside the data volume) |
| `/health` | open | only to a direct probe on the server itself |

The hub never trusts a header to decide who you are. It does not matter whether the reverse proxy
adds `X-Forwarded-For`; a request is public either way.

## Install with Docker (recommended)

You need a VPS with Docker, and a DNS `A`/`AAAA` record such as `hub.example.com` pointing at it.

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env && nano .env                 # HUB_DOMAIN=hub.example.com, ACME_EMAIL=…

# The key that encrypts provider API keys at rest. Keep a copy somewhere safe (password manager):
# without it, stored provider keys cannot be read.
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key

docker compose up -d
docker compose exec 9aihub 9aihub user add admin --owner      # asks for the owner password
```

Open `https://hub.example.com`, sign in as the owner, then:

1. **My account** → turn on two-step verification (TOTP).
2. **Providers** → add the company's API keys.
3. **Users** → create a basic account per person; **Keys** → give each one a key with limits.

[Caddy](https://caddyserver.com/) gets and renews the TLS certificate automatically. Only Caddy
publishes ports (80 and 443); the hub listens inside a private Docker network and accepts the
client IP from Caddy's address only (`NINEAIHUB_TRUSTED_PROXIES=172.30.0.10`).

There is **no web setup page**: until the owner exists, the dashboard shows only the sign-in
screen, so nobody can claim the hub by reaching it first.

### Managing from the shell

Users and keys are stored in the database, so these commands work while the hub runs:

```sh
alias hub='docker compose exec 9aihub 9aihub'
hub user add alice                         # basic account (asks for a password)
hub key create --user alice --daily-tokens 500000 --monthly-usd 50 --rpm 30 --models 'hub/*' --expires 90d
hub key list
hub key revoke alice-laptop                # takes effect on the next request
hub user disable alice                     # ends sessions, keys stop working
hub user reset-password admin --reset-totp # owner locked out
```

Provider keys are best added in the dashboard (they apply at once). `hub add-key <provider>` also
works but needs a restart (`docker compose restart 9aihub`).

## Install without Docker (systemd)

Download the Linux binary from the [releases page](https://github.com/modoro-digital/9AiHub/releases)
(or build it: `pnpm -C apps/desktop build && cargo build --release -p nineaihub --features embed-ui`),
then:

```sh
sudo install -m 0755 9aihub /usr/local/bin/9aihub
sudo useradd --system --home-dir /var/lib/9aihub --shell /usr/sbin/nologin 9aihub
sudo install -d -m 0750 -o root -g 9aihub /etc/9aihub
openssl rand -hex 32 | sudo install -m 0440 -o root -g 9aihub /dev/stdin /etc/9aihub/secrets.key
echo 'NINEAIHUB_PUBLIC_URL=https://hub.example.com' | sudo tee /etc/9aihub/9aihub.env
sudo cp deploy/9aihub.service /etc/systemd/system/ && sudo systemctl daemon-reload
sudo systemctl enable --now 9aihub
sudo -u 9aihub NINEAIHUB_HOME=/var/lib/9aihub 9aihub user add admin --owner
```

The unit binds `127.0.0.1:31391` and runs with systemd sandboxing (read-only system, private `/tmp`,
no capabilities). Put a TLS reverse proxy in front on the same host, for example Caddy with
[`deploy/Caddyfile.host`](../deploy/Caddyfile.host):

```
hub.example.com {
	reverse_proxy 127.0.0.1:31391 {
		flush_interval -1
	}
}
```

Loopback is always a trusted proxy, so the client IP from Caddy's `X-Forwarded-For` is used for
the audit log and sign-in throttling. With nginx, forward `Host` and `X-Forwarded-For`, and turn off
buffering for streaming (`proxy_buffering off;`).

## Settings

Flags override environment variables, which override `[server]` in `config.toml`.

| Flag | Environment | `config.toml` | |
|---|---|---|---|
| `--server` | `NINEAIHUB_SERVER=1` | `[server] enabled = true` | turn server mode on |
| `--public-url URL` | `NINEAIHUB_PUBLIC_URL` | `public_url = "https://…"` | **required**; `https://`, host name only (no path) |
| `--trusted-proxy IP/CIDR` (repeat) | `NINEAIHUB_TRUSTED_PROXIES=a,b` | `trusted_proxies = [...]` | proxies allowed to report the client IP (loopback is always trusted) |
| `--host` / `--port` | `NINEAIHUB_HOST` / `NINEAIHUB_PORT` | `host` / `port` | bind address (default `127.0.0.1:31391`) |
| | `NINEAIHUB_FREE_INCLUDE_TRIAL=1` | `free_include_trial_providers = true` | keep NVIDIA NIM and Cohere trial keys in `hub/free` (off by default; see below) |
| | `NINEAIHUB_SECRETS_KEY` or `NINEAIHUB_SECRETS_KEY_FILE` | | **required**: 32-byte key, 64 hex chars or base64 |
| | `NINEAIHUB_HOME` | | data directory (`/data` in the image) |

Example without Docker or systemd:

```sh
NINEAIHUB_SECRETS_KEY_FILE=/etc/9aihub/secrets.key \
  9aihub serve --server --public-url https://hub.example.com
```

The hub refuses to start in server mode without `--public-url`, with a plain `http://` URL (except
`localhost`), or without a secrets key. Binding a non-loopback address does not need
`NINEAIHUB_ALLOW_REMOTE` in server mode, because no request gets local privileges.

**Client IP.** When the TCP peer is a trusted proxy, the client is the right-most address in
`X-Forwarded-For` that is not itself a trusted proxy. From anybody else, `X-Forwarded-For`,
`X-Real-IP` and `CF-Connecting-IP` are ignored. The client IP only feeds the audit log and per-IP
sign-in throttling; it never grants access.

**`hub/free` on a server.** In server mode the built-in `hub/free` profile skips **NVIDIA API
Catalog** and **Cohere** keys. NVIDIA's [API Trial Terms of Service](https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf)
allow the trial API only "for internal testing and evaluation purposes, not in production" (§1.4)
and forbid making the service "available to others" (§4.2); Cohere's
[pricing page](https://cohere.com/pricing) says trial keys are not for production or commercial use.
A hub that serves a whole company does not fit those terms. The route reason says why the targets
were skipped, and **Providers → Free tiers** shows "Not in hub/free on a server" on those cards.
Calling them directly (`nvidia/…`) or from your own profile still works: that is your explicit
choice. If your agreement with NVIDIA or Cohere allows a shared hub (for example an NVIDIA AI
Enterprise licence or a Cohere production key), set `free_include_trial_providers = true`; the hub
logs a warning at start-up. Other free tiers (Gemini, Groq, Cerebras, OpenRouter `:free`, SambaNova,
Requesty) stay in `hub/free`; check each provider's terms for shared use yourself.

**Cloudflare in front?** Proxying `hub.example.com` through Cloudflare (orange cloud) works: Caddy
still terminates TLS on the VPS. Add Cloudflare's ranges to `trusted_proxies` only if Cloudflare
connects to the hub directly.

## Using the hub

```sh
# OpenAI-compatible tools
export OPENAI_BASE_URL=https://hub.example.com/v1
export OPENAI_API_KEY=sk-hub-u-…
# Anthropic-compatible tools (Claude Code, …)
export ANTHROPIC_BASE_URL=https://hub.example.com
export ANTHROPIC_AUTH_TOKEN=sk-hub-u-…
```

See [clients.md](clients.md) for per-tool settings. Each person can sign in to see their own keys,
limits and usage, and chat in the browser through their own key.

## Backups

Everything is in the data directory (Docker volume `9aihub_9aihub-data` mounted at `/data`, or
`/var/lib/9aihub`): `config.toml`, `9aihub.db` (users, keys, usage, audit log) and `secrets.json`
(provider keys and TOTP seeds, encrypted).

```sh
# Docker: consistent copy while running (SQLite online backup), then archive the volume
docker compose exec 9aihub sh -c 'cd /data && tar czf - config.toml secrets.json providers' > 9aihub-config-$(date +%F).tgz
docker run --rm -v 9aihub_9aihub-data:/data -v "$PWD":/backup debian:bookworm-slim \
  sh -c 'cp /data/9aihub.db /backup/9aihub-$(date +%F).db'
```

For a fully consistent database copy, stop the hub briefly (`docker compose stop 9aihub`) or use
`sqlite3 9aihub.db ".backup out.db"` on the host. Back up the **secrets key separately** from the
data: a backup without the key does not reveal provider keys, and the key without the backup is
useless. If the key is lost, the hub cannot read `secrets.json`; re-enter the provider keys (and
re-enrol TOTP) after moving the old file away.

Restore: put the files back in an empty data directory with the same secrets key, then start the hub.

## Upgrades

```sh
cd 9AiHub/deploy
docker compose pull && docker compose up -d       # or set NINEAIHUB_VERSION in .env to pin a release
```

Back up first. The database schema migrates forward on start; downgrades are not supported.
systemd installs: replace `/usr/local/bin/9aihub` and `sudo systemctl restart 9aihub`.

## Rotating keys and credentials

- **A person's hub key**: create a new key, hand it over, then `hub key revoke <old>` (immediate).
- **A provider API key**: add the new key in *Providers*, then disable or delete the old account.
- **The owner password / 2FA**: *My account*, or `hub user reset-password admin [--reset-totp]`
  (also ends every session).
- **Everyone's sessions**: disabling and re-enabling an account, or a password reset, ends its sessions.
- **The secrets key** (`NINEAIHUB_SECRETS_KEY_FILE`): there is no in-place re-key yet. Export the
  provider keys from your own records, stop the hub, move `secrets.json` away, start with the new key,
  re-add the provider keys and ask users to re-enrol TOTP. Plan this as maintenance.
- **The admin token / owner proxy key** in `config.toml` are not usable over HTTP in server mode;
  you can still rotate them by deleting the lines and restarting.

## Firewall

Open only SSH, 80 and 443. The hub port (31391) must not be reachable from the internet.

```sh
sudo ufw default deny incoming
sudo ufw allow OpenSSH
sudo ufw allow 80/tcp
sudo ufw allow 443/tcp
sudo ufw allow 443/udp        # HTTP/3 (optional)
sudo ufw enable
```

Docker publishes ports with its own iptables rules, past `ufw`. The compose file publishes only
Caddy's 80/443, so the hub port stays private; don't add a `ports:` entry for the `9aihub` service.

## Hardening checklist

- Turn on **2FA** for the owner right after the first sign-in.
- Give every person their own account and key; set limits; use `--expires` for contractors.
- Leave *Accept the owner's proxy key* off.
- Keep the secrets key outside the data volume and its backups.
- Watch the **Audit log** for failed sign-ins and key changes.
- Optional: put [Cloudflare Access](remote-access.md#optional-cloudflare-access) or a VPN in front of
  the dashboard, with a bypass for `/v1/*`.

## Troubleshooting

| Symptom | Fix |
|---|---|
| `server mode needs the public URL` | set `NINEAIHUB_PUBLIC_URL=https://hub.example.com` |
| `server mode stores provider keys encrypted at rest` | set `NINEAIHUB_SECRETS_KEY_FILE` (or `NINEAIHUB_SECRETS_KEY`); in Docker check that `secrets/9aihub_secrets_key` exists and is readable by uid 10001 |
| `the secrets key does not match this file` | you started with a different key than the one that wrote `secrets.json`; nothing was changed |
| `421 Misdirected Request` | the proxy sends a different `Host` than `public_url`; keep the `Host` header |
| Sign-in works but every action says CSRF | the proxy changes `Origin` or `Host`; pass both through unchanged |
| Everyone shares one IP in the audit log | add the proxy's address to `NINEAIHUB_TRUSTED_PROXIES` |
| `9aihub status` says server mode | expected: use the dashboard or `9aihub key list` |
