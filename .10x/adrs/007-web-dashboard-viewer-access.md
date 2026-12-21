# ADR-007: Hub-served web dashboard with read-only Viewer access

**Status:** Accepted (user approved 2026-12-21) · **Date:** 2026-12-21 · **Feature:** v0.2-codex-web
**Author:** 10x-Team (Architect + Security + Staff Engineer)

## Context
Users want to open the dashboard from another machine or phone via a link. In v0.1 the dashboard exists only in the Tauri app, and `/api/*` is loopback-only and rejects proxied requests by design (an admin token can read and change provider keys and spend money).

## Decision
1. **The hub serves the web dashboard**, a browser build of `apps/desktop` (same React code with a web transport). The CLI `9aihub serve --ui` (or config `ui = true`) embeds the built assets in the binary via `include_dir`/`rust-embed` behind a cargo feature, and `NINEAIHUB_UI_DIR` still overrides it.
2. **Two roles:**
   - **Admin**: the existing `/api/*`. Stays loopback-only with no proxies. Nothing changes.
   - **Viewer**: a new `/view/api/*`, read-only, with a separate token (`sk-hub-view-…`, rotatable, revocable).
     - Exposes stats, usage breakdown, topology, a redacted request log, provider health, and SSE flow/request events.
     - Never exposes keys, base URLs with credentials, prompt or response content, the admin token, or the proxy key.
     - Allowed from tunnels and proxies.
3. **Sharing:**
   - `9aihub share` prints a viewer link, `https://<host>/#/?view=<token>`. The token sits in the URL fragment, so it never appears in server or tunnel logs.
   - `9aihub share --tunnel cloudflare|tailscale` helps start `cloudflared tunnel --url` or `tailscale serve` when those binaries are installed. We never bundle them.
   - The tunnel hostname is added to the Host allowlist only for `/view/*` and static assets.
4. **Web UI viewer mode:**
   - A login screen takes the token (from the fragment or pasted).
   - With a viewer token, all write controls are hidden and the Chat page is disabled.
   - Admin mode in a browser works only on localhost.
5. **Hardening:**
   - Viewer endpoints are rate-limited (simple per-token token bucket).
   - Constant-time token compare.
   - Viewer is off by default (no token until `9aihub share` or a desktop toggle creates one).
   - Revoke with `9aihub share --revoke`.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Allow admin API over tunnel with token | Simple | One leaked link = stolen provider keys + spend | Unacceptable blast radius |
| Host dashboard on Cloudflare (SaaS) | Nice URL | Hub data/keys leave the user's machine; ops cost | Breaks local-first positioning |
| Separate read-only static export | Very safe | Not live | Users want live view |

## Consequences
- Positive: phone/remote monitoring with low blast radius. The same UI codebase serves desktop and web.
- Negative: two auth surfaces to test. The UI needs a transport abstraction (Tauri vs fetch).
- Risks:
  - The viewer leaks usage metadata (model names, client names, costs). Mitigation: document it, off by default, and revocable.
  - DNS rebinding. Mitigation: the Host allowlist stays in place.
