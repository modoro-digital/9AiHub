# Security policy

9AIHub handles API keys and sits between your tools and paid APIs, so we take security reports
seriously.

## Reporting a vulnerability

**Please don't open a public issue.** Report privately through GitHub:

1. Go to the repository's **Security** tab → **Report a vulnerability**
   (<https://github.com/modoro-digital/9AiHub/security/advisories/new>).
2. Include the version or commit, your OS, steps to reproduce, and the impact you see.

We aim to acknowledge reports within **3 business days** and to agree on a fix and disclosure
timeline with you within **14 days**. We credit reporters in the advisory unless you'd rather stay
anonymous.

## Supported versions

Until 1.0, only the **latest release** receives security fixes.

## Scope

Especially interesting:

- Leaking provider API keys or the local `sk-hub` key (logs, SQLite, error messages, the admin API, client config files)
- Bypassing local-key authentication on the proxy or `/api/*` admin endpoints
- The server becoming reachable from other hosts with default settings
- `connect`/`disconnect` corrupting or exposing client config files, or writing outside the expected paths
- Request smuggling, SSRF through provider `base_url` overrides, or path traversal in provider override files
- Prompt or response bodies being persisted despite the metadata-only design
- The read-only viewer (`/view/api/*`, `sk-hub-view-…`): anything that leaks keys, base URLs,
  prompts, responses or upstream error text, lets a viewer token write or reach `/api/*` / `/v1/*`,
  or lets a view host (tunnel host name) reach anything beyond `/view/*` and the static UI

Out of scope: issues that need an attacker who already runs code as your user, exposing 9AIHub to
the internet yourself (for example a Cursor tunnel) without the `sk-hub` key, and vulnerabilities in
upstream providers.

## Design notes

- Binds to `127.0.0.1` by default. Clients and the admin API authenticate with a generated local key.
- Provider keys are stored in the OS keychain, or in a `0600` file as a fallback.
- Request logs hold metadata only. There is no telemetry.
- 9AIHub never reads, stores or proxies subscription OAuth tokens.
- Read-only sharing (ADR-007) is off by default. The viewer token is a third secret that only reads
  redacted usage metadata. It is accepted through tunnels (unlike the admin token), rate-limited
  per token and compared in constant time. Share links carry it in the URL fragment, which never
  reaches server or tunnel logs.
- Threat notes for sharing:
  - A leaked link exposes usage metadata: tools, models, costs, account labels. Rotate or revoke it.
  - A tunnel puts the dashboard on the internet. Only `/view/*` and static files answer on tunnel
    host names. The admin API also rejects any proxied request.
  - DNS rebinding: the Host allowlist stays on. View hosts must be recorded explicitly.
  - Brute force: the token has 32 random alphanumerics (~190 bits), and failed attempts are
    rate-limited.
  - Clickjacking and referrer leaks: dashboard responses send `X-Frame-Options: DENY` and
    `Referrer-Policy: no-referrer`.
