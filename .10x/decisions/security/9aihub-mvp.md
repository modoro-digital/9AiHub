# Security — 9aihub-mvp
Verdict 2026-12-21 (`3f13e37`): **ship-with-fixes.** Full detail: `.10x/reviews/2026-12-21-security-review.md`.

Decisions:
- **Split the keys** (amends ADR-005): the proxy key (`sk-hub-…`, written to client configs) is valid only on `/v1/*`. A separate admin token (never written to client configs; the desktop gets it via Tauri IPC, the CLI from the 0600 config) is required for `/api/*`. `/api/*` also requires a loopback peer and no `Forwarded`/`X-Forwarded-For` header.
- A provider secret is bound to its origin: changing an account's `base_url` to another origin requires re-entering the key.
- Untrusted request content must never take down the process: `panic = "unwind"`, plus `catch_unwind` around Squeeze.
- Files that contain a key are written 0600 (tmp, target when created, backups). Never world-readable.
- Host-header allowlist (DNS-rebinding defense in depth); dev CORS origins only in debug builds.
- SSRF through `base_url` is accepted for a single-user local tool once the admin token is separate; documented in SECURITY.md.
- ToS: no code touches vendor OAuth/session tokens (verified by grep). Re-review when the CLI Bridge lands.

## Security gates
`cargo deny check` in CI; fuzz/property tests for Squeeze and translators; S1 and S2 fixed before tag; a grep gate in CI for `oauth|refresh_token|\.credentials|auth\.json` outside docs.
