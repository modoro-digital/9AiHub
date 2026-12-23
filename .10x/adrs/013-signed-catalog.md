# ADR-013: Free, self-updating, signed model & price catalog

**Status:** Accepted · **Date:** 2026-12-23 · **Feature:** signed-catalog
**Author:** 10x-Team (Architect + Security + Staff Engineer)

## Context
Prices, context windows, new models and free tiers change weekly. Today they only reach users
when they download a new binary, so a company hub on a VPS keeps routing (and costing) with
last month's numbers. A competing router sells the same data as a $19/yr subscription. We want
it free, the same day a provider file lands on `main`, with no server of ours to run and no
telemetry, and without giving whoever controls the download URL a way to redirect API keys or
run code on users' machines.

Forces: `providers/*.toml` stays the source of truth (each file cites its sources and is
validated by tests); the registry is already swappable at runtime (`AppState::set_registry`);
cargo-deny allows BSD/MIT/Apache crates; CI has no signing key yet.

## Decision

### Bundle (`catalog.json`, schema 1)
```json
{ "schema": 1, "sequence": 1766478000, "generated_at": "2026-12-23T08:20:00Z",
  "source_commit": "abc1234", "providers": [ <Provider as JSON, same fields as the TOML> ] }
```
* Built by `catalog-tool build` (a bin of `hub-registry`) from `providers/*.toml` with the same
  parser and validation as the built-in registry, so a bad file fails the workflow, not users.
* `sequence` = committer time (unix seconds) of the commit it was built from. Monotonic on
  `main`, identical for re-runs of the same commit, no counter to store.
* `catalog.json.sig` = lowercase hex Ed25519 signature (64 bytes → 128 hex chars) over the
  exact bytes of `catalog.json`. Crate: `ed25519-dalek` 3 (BSD-3-Clause, pure Rust).

### Publishing (no server of ours)
`.github/workflows/catalog.yml` runs on pushes to `main` that touch `providers/**` (and
manually). It builds, signs with the repo secret `CATALOG_SIGNING_KEY` (64 hex chars = the
32-byte Ed25519 seed), verifies the signature with the public key printed by the tool, and
force-pushes the two files to an orphan branch `catalog`. Clients read
`https://raw.githubusercontent.com/modoro-digital/9AiHub/catalog/catalog.json` (+ `.sig`).
Without the secret the workflow fails with a clear message (and does nothing else).
A branch, not a rolling release: raw.githubusercontent.com answers ETag/304 directly, there is
no redirect, and the Releases page / "latest release" links stay clean.

### Trust
* Public key = `hub_registry::catalog::CATALOG_PUBLIC_KEY` (hex constant). It ships **empty**:
  an empty key disables remote updates entirely (no request is made) until the maintainer puts
  the real key in code. `[catalog] public_key` may override it (self-hosted mirrors / company
  catalogs); whoever can edit config.toml already controls the hub.
* Order of checks: size cap (catalog ≤ 4 MiB, sig ≤ 1 KiB, enforced while streaming) →
  signature over raw bytes → strict JSON (`deny_unknown_fields` on the envelope) → `schema == 1`
  → `sequence` > cached sequence (equal = same catalog, rollback rejected) → every provider
  re-validated with the registry validator; invalid entries are skipped and listed.
* HTTPS only (plain `http://` allowed only for loopback hosts, for local mirrors and tests);
  redirects followed only to HTTPS, at most 3. 20 s timeout.
* The catalog is data only: providers of `kind = "cli-bridge"` are never added or changed by it
  (a bridge spawns a local program), and nothing in it is executed.

### Overlay (precedence, lowest → highest)
1. Built-in providers compiled into the binary.
2. Catalog, **only if** `sequence` > the binary's own `BUILTIN_SEQUENCE` (committer time of the
   last commit touching `providers/` at build time, 0 when git is unavailable). This stops a
   cached old catalog from downgrading a freshly upgraded binary.
   * Existing provider: replace data fields — `name`, `docs`, `key_url`, `signup_url`, `tier`,
     `open_catalog`, `models` (prices, context, caps, aliases), `free_tier`. Connection fields
     (`kind`, `wire`, `base_url`, `auth`, `headers`, `path`, `bridge`) are kept from the
     binary: a catalog can never send existing users' keys to a new host or header.
   * New provider id: added whole (HTTP only; `base_url` must be HTTPS or loopback). It has no
     accounts until the user adds a key for it, so it receives nothing by default.
   * Providers missing from the catalog are kept (additive overlay).
3. User provider files in `<config_dir>/providers/` (including dashboard custom providers):
   same id replaces the provider whole, as before. Account-level `base_url` overrides are
   untouched. User data always wins.

### Hub behaviour
* `[catalog]`: `auto_update = true` (opt-out), `url` (default above), `public_key` (default
  built-in). Env `NINEAIHUB_CATALOG_AUTO_UPDATE=0|1` overrides `auto_update` (Docker).
* Desktop, `9aihub serve` and server mode: a background task checks ~20 s after start, then
  hourly ticks fetch only when the last check is ≥ 24 h old (1 h after a failure). Conditional
  GET with `If-None-Match` / `If-Modified-Since`; 304 = no change.
* Cache in `<data_dir>/catalog/`: `catalog.json`, `catalog.json.sig`, `state.json` (etag,
  last-modified, fetched/checked times, last error). Written atomically (temp + rename). The
  cache is re-verified on every start; a bad or older cache is ignored.
* On any failure: keep the current catalog, log a warning, record `last_error`.
* No telemetry: requests carry only `User-Agent: 9aihub/<version>`, no ids, no query string.
* API (owner/admin only): `GET /api/catalog` (status), `POST /api/catalog/refresh` (check now,
  ignores the 24 h window, works even with `auto_update = false`), `PUT /api/catalog`
  `{auto_update}` (saved to config.toml). CLI: `9aihub catalog status|update` (admin API when
  the hub runs, otherwise directly on the cache). Dashboard: Settings → "Model catalog" card.
* `catalog-tool keygen` prints a new secret seed + public key for the maintainer.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Our own catalog server/API | Analytics, instant revocation | A server to run and pay for; telemetry temptation; single point of failure | Goal is free and zero-ops |
| Unsigned JSON over HTTPS from GitHub | Simplest | Anyone who takes over the repo/branch or a TLS MITM (corporate proxies) rewrites prices and adds providers | Signature is cheap; keys stay offline from GitHub |
| minisign format (`minisign-verify`) | Standard tooling, verify-only crate | Signing in CI needs the minisign/rsign binary; key file format and trusted comments to handle | `ed25519-dalek` gives sign + verify in one small Rust tool |
| Rolling GitHub release `catalog` | Familiar | Redirect to a CDN host, pollutes Releases / "latest" links | Orphan branch on raw.githubusercontent.com |
| Catalog may also change base_url/auth | Fixes moved endpoints without a release | A leaked signing key could redirect every user's API keys | Connection fields change only with a binary release |
| Monotonic counter in the repo | Exact | Needs a commit per catalog or stored state | Commit time is monotonic and free |

## Consequences
### Positive
- Every user gets new models/prices the day they merge, for free, with no server.
- Tampering, rollback and oversized responses are rejected before any data is used.
- Offline hubs keep working from the last good catalog or the built-ins.

### Negative
- Remote updates stay off until the maintainer creates the key, adds the secret and sets the
  public key constant (3 steps, docs/catalog.md).
- A moved provider endpoint still needs a binary release.
- Key rotation needs a binary release (old binaries keep trusting the old key).

### Risks
- Signing key leak → attacker can change prices/models and add *new* providers (no keys flow to
  them unless a user adds one). Mitigation: secret only in GitHub Actions, rotate via release,
  connection fields of existing providers immutable.
- GitHub raw outage → hub keeps last good catalog.
- Commit clock skew could make a catalog look older → it is simply ignored until the next one.

## Dependencies
- ADR-002 (declarative registry), ADR-005 (privacy: no telemetry), ADR-010 (server mode).
- Constrains future schema changes: breaking changes bump `schema`; old binaries reject and keep
  their current catalog. Additive provider fields are ignored by old binaries.
