# Remote dashboard: watch your hub from a phone or another computer

9AIHub serves its dashboard in the browser, and it can give you a **read-only link** to open it from
your phone, a laptop or a teammate's machine. People with the link can watch the traffic. They can't
change anything, and they never see keys, prompts or replies.

Sharing is **off by default**. It stays off until you turn it on.

## Quick start

```sh
9aihub serve                       # in one terminal
9aihub share                       # creates the viewer token and prints the link
9aihub share --tunnel cloudflare   # optional: a public https link through Cloudflare
```

`9aihub share` prints something like:

```
Read-only dashboard links (anyone with a link can watch usage; nothing can be changed):

  This computer  http://127.0.0.1:31391/#/?view=sk-hub-view-…
```

When you open the link, the page moves the token out of the address bar into the tab's
`sessionStorage`, so it doesn't stay in your browser history. If you open the dashboard without a
link, a sign-in screen asks you to paste a link or token.

In the desktop app, go to **Settings → Share dashboard** to turn sharing on or off, copy the link,
rotate it or revoke it.

## Reaching the hub from another network

The hub only listens on `127.0.0.1`. To reach it from elsewhere, put a tunnel in front of it.
9AIHub never bundles or downloads tunnel software. It only uses tools you have installed yourself.

### Cloudflare quick tunnel (public `https://….trycloudflare.com` URL)

```sh
9aihub share --tunnel cloudflare
```

This needs [`cloudflared`](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/)
on your `PATH` (`brew install cloudflared`, `winget install --id Cloudflare.cloudflared`). The
command:

1. runs `cloudflared tunnel --url http://127.0.0.1:<port>`;
2. reads the `trycloudflare.com` address from its output;
3. records that host name as a **view host**;
4. prints the full viewer link.

Press Ctrl-C to stop the tunnel. Quick-tunnel addresses change on every run.

### Tailscale (your tailnet only)

```sh
9aihub share --tunnel tailscale
```

This reads your machine's tailnet name (`tailscale status --json`), records it as a view host and
prints the command to run:

```sh
tailscale serve --bg http://127.0.0.1:31391
```

It also prints the link, `https://<machine>.<tailnet>.ts.net/#/?view=…`. Only devices on your
tailnet can open it. Stop serving with `tailscale serve reset`.

### Any other reverse proxy

Record the public host name, then point your proxy at `http://127.0.0.1:<port>`:

```sh
9aihub share --host dashboard.example.com
# or, without touching the config file:
NINEAIHUB_VIEW_HOSTS=dashboard.example.com 9aihub serve
```

## Rotate and revoke

| Command | Effect |
|---|---|
| `9aihub share --rotate` | Creates a new token. Old links stop working at once. |
| `9aihub share --revoke` | Deletes the token and forgets the view hosts. Every link stops working, and sharing is off. |
| Settings → Share dashboard | The same actions from the desktop app (`POST`/`DELETE /api/share`). |

If the hub is running, the CLI applies these changes through the admin API, so they take effect
immediately. If it isn't running, the CLI edits `config.toml` instead.

## What viewers can see

| Visible | Never visible |
|---|---|
| Request metadata: time, client tool, requested and served model, provider, profile/tier, status code, latency, tokens, cost, savings | Prompts, responses and upstream error text (failed rows say only "request failed") |
| Usage stats, breakdowns by provider/model/client/profile, the live flow graph | Provider API keys, the proxy key (`sk-hub-…`), the admin token (`sk-hub-admin-…`) |
| Provider health: provider names, **account labels**, state, cooldown, latency, success counts | Base URLs (including any with credentials), account ids, the secrets backend, host and port |
| Default profile name, version, uptime | Settings, profiles, client configs, the model catalog: no write endpoint exists for viewers |

Usage metadata is still information. A viewer learns which tools and models you use and how much you
spend. Share the link only with people who may know that, and revoke it when you no longer need it.

## Security model

There are three secrets, and each works only on its own routes:

| Secret | Routes | Through a tunnel? |
|---|---|---|
| Proxy key `sk-hub-…` | `/v1/*` | Host allowlist only (unchanged) |
| Admin token `sk-hub-admin-…` | `/api/*` | **No.** Loopback peers only; any `Forwarded`/`X-Forwarded-*`/`X-Real-IP` header gets `403` |
| Viewer token `sk-hub-view-…` | `/view/api/*` | Yes |

- **Separate API.** The viewer API (`/view/api/*`) only has `GET` endpoints, and every response is
  redacted on the server. Neither the admin token nor the proxy key works there, and the viewer
  token doesn't work on `/api/*` or `/v1/*`.
- **Host allowlist.** A view host (from `view_hosts` in `config.toml` or `NINEAIHUB_VIEW_HOSTS`) is
  accepted only for `/view/*` and the static dashboard. `/api/*`, `/v1/*` and `/health` keep the
  normal allowlist, so they return `421` on a tunnel host name. Other host names are still refused,
  which defends against DNS rebinding.
- **Token in the fragment.** The token rides after `#`, so browsers never send it to the hub, the
  tunnel or their logs. The UI sends it as `Authorization: Bearer`.
- **Constant-time comparison and rate limit.** Each token has its own token bucket: a burst of 120
  requests, refilling at 2 per second. Failed attempts share a separate bucket, which throttles
  guessing without locking out real viewers. Over the limit, the hub answers `429` with
  `Retry-After`.
- **Browser hardening.** Dashboard and viewer responses carry `X-Frame-Options: DENY`,
  `Referrer-Policy: no-referrer` and `X-Content-Type-Options: nosniff`. Viewer API responses also
  carry `Cache-Control: no-store`.
- **Admin access in the browser** works only on the hub's own computer. Open
  `http://127.0.0.1:31391/` and paste the admin token (`9aihub key --show`).

## Where the web UI comes from

Release builds of the `9aihub` CLI embed the dashboard: the `embed-ui` cargo feature compiles
`apps/desktop/dist` into the binary. To build it yourself:

```sh
pnpm -C apps/desktop install && pnpm -C apps/desktop build
cargo build --release -p nineaihub --features embed-ui
```

Without the feature, or without a built `dist`, the binary works the same but serves no UI at `/`.
The build only prints a warning. `NINEAIHUB_UI_DIR=/path/to/dist` serves a UI from disk, and it
always takes precedence over the embedded copy. The desktop app's hub embeds the UI too, so links
created from the desktop app work the same way.
