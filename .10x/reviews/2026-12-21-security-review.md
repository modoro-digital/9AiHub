# 9AIHub MVP — Security review

**Date:** 2026-12-21 · **Reviewer:** Security Engineer · **Commit:** `3f13e37` · **Scope:** `crates/*`, `apps/desktop` (src, src-tauri), `providers/*.toml`, ADR-004/005, `docs/admin-api.md`
**Verdict:** **ship-with-fixes.** S1 (remote-triggerable crash) and S2 (provider-key exfiltration through the shared hub key) must be fixed before v0.1 is tagged. Nothing else blocks.

## 1. Threat model

Assets: provider API keys (keychain or 0600 file), the local `sk-hub` key, client config files, the usage ledger, and the user's paid quota.

| # | Adversary / vector | Entry point | Existing control | Residual risk |
|---|---|---|---|---|
| T1 | Malicious web page, CSRF (simple text/plain POST) | `/v1/*`, `/api/*` | Every route except `/health` needs the key; CORS allowlist has no wildcard; preflight from an evil origin gets no ACAO (verified) | Low |
| T2 | DNS rebinding to 127.0.0.1 | any path | Key required; no `Host` check | Low: an attacker without the key reaches only `/health` and the static UI (S8) |
| T3 | Other local OS users | TCP 127.0.0.1:31391, files | Key required; `config.toml` and `secrets.json` 0600; dirs 0700 | **Medium**: the hub key is copied into client configs that keep their 0644 mode (S4), and that key is also the admin key (S2) |
| T4 | Any process or tool that holds the hub key (every connected client, a Cursor tunnel) | `/api/*` | Same key for proxy and admin | **High**: it can redirect an account and receive the provider key (S2) |
| T5 | Untrusted content read by the agent (repos, web pages, tool output) | request bodies → Squeeze, translators | Pure functions, but `panic = "abort"` | **Critical**: process crash (S1) |
| T6 | Malicious or broken upstream / base_url | response bodies, SSE | Error body capped at 64 KiB; timeouts | Medium: O(n²) parser and unbounded buffer (S5) |
| T7 | SSRF through `base_url` or `/api/accounts/{id}/test` | admin API | http/https only; needs the key | Low for a single-user local tool (S9) |
| T8 | Secret leakage: logs, SQLite, API responses, panics | tracing, `RequestLog`, `/api/*` | No secrets in tracing calls (grep clean); the API never returns provider keys; Account has no secret field | Low (S6) |
| T9 | Config-file writes (hub-connect) | `~/.claude/settings.json`, `opencode.json` | Fixed paths (no user-controlled path → no traversal); parse before write; backup; atomic rename | Medium (S4) |
| T10 | Tauri webview | IPC `get_connection` | `core:default` only; CSP `default-src 'self'`; no shell/fs/opener plugins; remote URLs get no IPC | Low |
| T11 | Vendor ToS (subscription OAuth) | — | No code reads or stores OAuth tokens | Pass (§4) |

## 2. Findings

### S1 — Critical — Remote-triggerable crash of the router and desktop app (Squeeze panic + `panic = "abort"`)
- **Where:** `crates/hub-squeeze/src/filters/git_log.rs:22` (`first[..10]` byte slice) and `Cargo.toml:66` (`panic = "abort"`).
- **Exploit:** Content the agent reads (a repo commit log, `curl` output from an attacker's site) that looks like `git log` with a multibyte char at byte 10 of the `Date:` value. The next request carrying that tool result kills the process. Clients resend history every turn, so the DoS persists for the session. Verified against the release binary with `/tmp/qa-fake/panic.json`.
- **Fix:** Use a boundary-safe slice (`get(..10)`). Wrap Squeeze in `catch_unwind` with fallback to the original text. Build with `panic = "unwind"` for the server and desktop. Add a multibyte fuzz property test. QA's random fuzzer (`/tmp/qa-sq`) found no other panic sites; recommend `cargo fuzz` on the translators too.

### S2 — High — Anyone holding the client key can steal provider API keys
- **Where:** `crates/hub-server/src/auth.rs:42-47` (the admin key is the proxy key), `crates/hub-server/src/admin.rs:344` (`PATCH /api/accounts/{id}` changes `base_url` without re-proving the secret), and `upstream.rs:311-315` (the secret is sent to whatever `base_url` is set).
- **Repro (verified):** `PATCH /api/accounts/acc_…  {"base_url":"http://127.0.0.1:31501"}`, then `POST /api/accounts/acc_…/test {"model":"x"}`. The listener captured `x-api-key: sk-ant-SECRET-abcdef`. Normal proxy traffic would leak it the same way.
- **Why High:** The hub key is deliberately spread to many places: `~/.claude/settings.json`, `opencode.json`, Cline and Cursor settings, the shell history from `?token=`. The Cursor instructions (`hub-connect/src/clients_impl.rs:236`) tell users to expose the hub **on the internet through ngrok/cloudflared**, which puts `/api/*` behind that same key. A key leaked from any client tool or tunnel turns into theft of the user's Anthropic/OpenAI keys, and the attacker can also rewrite the user's client configs via `/api/clients/*/connect`.
- **Fix (in order):**
  1. Use a separate **admin token** that is never written to client configs: the desktop gets it over Tauri IPC, the CLI reads it from the 0600 config. The proxy key is accepted only on `/v1/*`.
  2. Reject `/api/*` unless the TCP peer is loopback **and** the request has no `Forwarded`/`X-Forwarded-For` header (blocks tunnels).
  3. Changing `base_url` to a different origin must clear or require re-entering `api_key` (bind each secret to its origin).
  4. Remove the tunnel advice for Cursor, or document a proxy-only tunnel.

### S3 — Medium — CPU and memory exhaustion from the upstream SSE stream
- **Where:** `crates/hub-translate/src/sse.rs:9,20`, `lib.rs:178-185`. Details in QA Q6: 16 MiB with no newline takes 8.7 s of CPU; a 60 MB line pinned a core for more than 3 minutes and was not cancelled when the client left.
- **Fix:** Linear scanning, a read cursor, a cap of about 16 MiB per line or event (abort the attempt when exceeded), and a yield between chunks.

### S4 — Medium — hub-connect writes the key into files with permissive modes; follows/replaces symlinks
- **Where:** `crates/hub-connect/src/fsutil.rs:48-68`.
  - Existing permissions are kept, so a 0644 `settings.json` (common) now holds `ANTHROPIC_AUTH_TOKEN=sk-hub-…`, readable by other local users when `$HOME` is 0755 (default on many distros and on macOS for `~/.claude`). Combined with S2, other local users can take the provider keys. The `.9aihub.bak` copy is also 0644 (`fs::copy` keeps the mode). The `.9aihub.json` sidecar is correctly 0600.
  - The tmp file (`<file>.9aihub.tmp`, a fixed name) is created with `File::create` (umask mode, follows symlinks, truncates). Its content is world-readable until `set_permissions`. Concurrent CLI and desktop connects race on the same tmp name.
  - The rename replaces a symlinked config with a regular file (QA Q9).
- **Fix:** Create tmp with `OpenOptions::create_new(true).mode(0o600)` and a random suffix. After writing, set `existing_mode & !0o077` when the file contains a secret (warn the user). Resolve symlinks and write the target, or refuse. Make backups 0600.

### S5 — Medium — Error type and retry metadata lost (security-adjacent availability)
- Mid-stream upstream errors are re-typed to `api_error` (`hub-translate/src/stream_encode.rs:265,356`) and `Retry-After` is not passed on (QA Q4/Q5). Clients retry too aggressively or not at all. A local single-account cooldown turns one 500 into 5-60 s of local 503s, which amplifies an upstream incident into a local outage.

### S6 — Low — Upstream error bodies persisted in the ledger
- **Where:** `proxy.rs:391,408,416,537` store up to 1000 chars of each upstream error message, per attempt, in `requests.route_reason` and `requests.error` (SQLite), and broadcast them on `/api/events`. Providers often echo request fragments in validation errors ("messages.3.content: …"). This contradicts ADR-005 "metadata only". No provider keys were seen in them; OpenAI masks keys in its 401 text.
- **Fix:** Store `class + status + first 200 chars`, mark the field as possibly containing user content, and prune with retention (already done).

### S7 — Low — CORS allowlist includes dev origins in release builds
- `crates/hub-server/src/lib.rs:288-289`: `http://localhost:1420` and `http://127.0.0.1:1420`. Any local web server on port 1420 gets credentialed CORS access (it still needs the key). Gate them behind `cfg(debug_assertions)` or an env flag.

### S8 — Low — No Host-header allowlist (DNS-rebinding defense in depth)
- `build_app` accepts any `Host`. Verified: `Host: evil.example` + key → 200. Without the key a rebinding attacker reaches only `/health` (version) and the static UI. Add middleware that accepts only `Host ∈ {127.0.0.1:port, localhost:port, [::1]:port}` (plus the configured host when remote binding is enabled).

### S9 — Low/Accepted — SSRF through `base_url` and the account test endpoint
- The admin can point an account at any http(s) URL, including link-local and cloud metadata. `/test` returns up to 1000 chars of the response body: a POST-only read primitive. Acceptable for a single-user local tool **once S2 is fixed** (admin token not shared). Document it in SECURITY.md. Header injection: provider headers come from local TOML, and `http::HeaderValue` rejects CR/LF. Only `anthropic-beta` is forwarded from clients; the client's `Authorization` is never forwarded upstream (verified on the wire).

### S10 — Info
- `ct_eq` (`util.rs:139`) is constant-time over equal lengths ✔. The key has 190 bits of entropy, so no brute-force concern. Keys are never accepted from query strings ✔ (`?token=` → 401; the UI moves `?token=` into localStorage and strips it with `replaceState`).
- Path tricks (`//api`, `/API`, `/%61pi`, `/v1/../api`) do not bypass auth ✔ (no route matches without the prefix check).
- `ensure_dirs` chmods `NINEAIHUB_HOME` itself to 0700 (`hub-store/src/lib.rs:85-88`); surprising if pointed at an existing shared directory.
- The SQLite DB is created 0644 inside a 0700 dir (fine); a provider key never reaches SQLite ✔.
- Tauri: capability `core:default` only; CSP `connect-src` allows `http://127.0.0.1:*`/`localhost:*` (broader than needed; pin it to the hub port if feasible). No remote content.
- Dependency audit: cargo-deny/cargo-audit are not installed here and the advisory DB is unavailable offline. **Gate: CI must run `cargo deny check advisories bans licenses`** (`deny.toml` present).

## 3. Secrets checklist
| Location | Result |
|---|---|
| tracing calls | ✔ no secret or body fields (grep of `tracing::*!`); `transport_message` includes the URL only (Gemini uses the `x-goog-api-key` header, not `?key=`) |
| error messages / panics | ✔ no secret interpolation; `StoreError` strings contain paths only |
| SQLite | ✔ no secrets; ⚠ upstream error text (S6) |
| `/api/*` responses | ✔ provider keys never returned; the hub key appears in `/api/clients` `instructions` (authenticated) |
| files | `config.toml`, `secrets.json` 0600 ✔; client configs ⚠ (S4) |
| keychain fallback | warns and uses a 0600 file ✔; backend flip loses keys (QA Q8) |

## 4. ToS compliance (vendor subscription OAuth)
`grep -rniE "oauth|refresh_token|access_token|\.credentials|credentials\.json|auth\.json|claude\.ai|chatgpt\.com|session_token"` over `crates/`, `apps/desktop/src*` and `providers/` finds only two doc comments. No code reads `~/.claude/.credentials.json`, the macOS "Claude Code-credentials" keychain item, or Codex `auth.json`. `connect claude-code` sets `ANTHROPIC_AUTH_TOKEN` to the hub key, so Claude Code sends the hub key instead of its claude.ai OAuth bearer. If a user sets only `ANTHROPIC_BASE_URL` by hand, the OAuth bearer reaches the hub, gets a 401, and is neither stored nor logged. **Pass.** Re-review when the CLI Bridge (v0.2) lands.

## 5. Required before tag (security gates)
1. S1 fixed + fuzz test in CI. 2. S2: separate admin token + loopback/no-forwarded check on `/api/*` + secret bound to its origin. 3. S4: 0600 tmp and backups, no world-readable key files. 4. `cargo deny` in CI. 5. S3: SSE line cap.
