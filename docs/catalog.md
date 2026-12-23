# Model & price catalog (free, signed, self-updating)

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

9AIHub knows each provider's models, prices, context windows and free tiers from the files in
[`providers/`](../providers/). They are compiled into the binary, so until now new models and price
changes only reached you with a new download.

The catalog fixes that, for free: whenever a provider file changes on `main`, GitHub Actions builds
a signed `catalog.json`, and every hub picks it up within a day, without upgrading. Design and
trade-offs: [ADR-013](../.10x/adrs/013-signed-catalog.md).

## What you get

- New models, new prices, context windows, capabilities, aliases and free-tier details for the
  providers you already use, the same day they are merged.
- New providers that were added to `providers/` after your release (HTTPS endpoints only).
- Cost tracking, `cheapest-first` combos, budgets and the `hub/free` profile use the new numbers at
  once; no restart.

## What it never does

- **It never changes where your keys go.** For a provider your binary already knows, the catalog
  only updates data (name, links, tier, models, prices, free tier). The base URL, auth scheme,
  headers, path and wire format only change with a new release.
- **Your files win.** A provider file in `<config dir>/providers/` (including custom providers
  added in the dashboard) replaces the provider entirely, whatever the catalog says. Account-level
  base URL overrides are untouched.
- **No code runs from it.** It is data. CLI Bridge providers (which start a program on your machine)
  are never added or changed by the catalog.
- **No telemetry.** One `GET` a day for `catalog.json` (with `If-None-Match` / `If-Modified-Since`,
  usually answered `304 Not Modified`) and one for `catalog.json.sig` when it changed. The request
  has no query string, cookies or identifiers; the only header that names us is
  `User-Agent: 9aihub/<version>`.

## How a download is checked

1. HTTPS only (plain `http://` only to `localhost` / `127.0.0.1`, for local mirrors). Redirects are
   followed only to HTTPS, at most 3. 20-second timeout.
2. Size limits while downloading: `catalog.json` ≤ 4 MiB, `catalog.json.sig` ≤ 1 KiB.
3. The Ed25519 signature is checked over the exact bytes **before** anything is parsed. The public
   key is built into the binary.
4. Strict JSON: unknown top-level fields are rejected; `schema` must be `1`.
5. `sequence` (the source commit's time) must not be older than the catalog already in use, so an
   old signed catalog cannot be replayed (rollback protection). A catalog not newer than the data
   compiled into your binary is kept but not applied.
6. Every provider is validated with the same rules as the built-in files; an entry this version
   does not understand is skipped and listed in the status.

On any failure the hub keeps what it has (last good catalog, or the built-in data), logs a warning,
shows the error in the status, and tries again an hour later.

The last good catalog is stored in `<data dir>/catalog/` (`catalog.json`, `catalog.json.sig`,
`state.json`) and verified again on every start, so an offline hub keeps its prices and a tampered
cache file is ignored.

## Turning it off, checking now

```toml
[catalog]
auto_update = false   # default true: check once a day
# url = "https://mirror.example.com/9aihub/catalog.json"   # signature is read from <url>.sig
# public_key = "…64 hex…"   # trust a different signer (your own catalog) instead of the built-in key
```

`NINEAIHUB_CATALOG_AUTO_UPDATE=0` (or `1`) overrides `auto_update`, handy for Docker. In server mode
the owner can switch the daily check off on the dashboard.

| Where | How |
|---|---|
| Dashboard | **Settings → Model catalog**: version, source, last check, signature, daily switch, **Check now** |
| CLI | `9aihub catalog status`, `9aihub catalog update` (uses the running hub, or updates the cache for the next start) |
| API (owner / admin token) | `GET /api/catalog`, `POST /api/catalog/refresh`, `PUT /api/catalog {"auto_update": false}` |

"Check now" works even with `auto_update = false`.

## Bundle format

`catalog.json`, published on the [`catalog` branch](https://github.com/modoro-digital/9AiHub/tree/catalog)
and read from `https://raw.githubusercontent.com/modoro-digital/9AiHub/catalog/catalog.json`:

```json
{
  "schema": 1,
  "sequence": 1798002602,
  "generated_at": "2026-12-23T08:20:00Z",
  "source_commit": "735e278…",
  "providers": [ { "id": "openai", "name": "OpenAI", "models": [ … ], "free_tier": { … }, … } ]
}
```

Providers have the same fields as the TOML files. `catalog.json.sig` is the Ed25519 signature of
the file's bytes as 128 hex characters.

## Running your own catalog

A company can publish its own signed catalog (for example with internal prices) and point its hubs
at it:

```sh
cargo run -p hub-registry --bin catalog-tool -- keygen            # keep the secret safe
export CATALOG_SIGNING_KEY=…secret…
cargo run -p hub-registry --bin catalog-tool -- build --providers ./providers \
  --sequence "$(date +%s)" --generated-at "$(date -u +%FT%TZ)" --out catalog.json
cargo run -p hub-registry --bin catalog-tool -- sign --in catalog.json --out catalog.json.sig
```

Serve both files over HTTPS and set `[catalog] url` and `public_key` on each hub. `sequence` must
grow with every new catalog.

## Maintainer setup (one time)

Remote updates are **off** in builds where `CATALOG_PUBLIC_KEY` is empty (as on `main` today): the
hub makes no request at all and uses its built-in data. To turn them on:

1. **Generate the key pair** on a trusted machine:
   ```sh
   cargo run -p hub-registry --bin catalog-tool -- keygen
   ```
   It prints a secret (64 hex) and a public key (64 hex). Store the secret in a password manager;
   never commit it.
2. **Add the secret to GitHub**: repository **Settings → Secrets and variables → Actions → New
   repository secret**, name `CATALOG_SIGNING_KEY`, value = the secret. (CLI:
   `gh secret set CATALOG_SIGNING_KEY -R modoro-digital/9AiHub`.)
3. **Put the public key in code**: set `CATALOG_PUBLIC_KEY` in
   [`crates/hub-registry/src/catalog.rs`](../crates/hub-registry/src/catalog.rs) to the public key
   (`pub const CATALOG_PUBLIC_KEY: &str = "…";`), merge, and release. Builds from then on check the
   catalog.

Then run the **Catalog** workflow once (Actions → Catalog → Run workflow) to create the `catalog`
branch. Afterwards it runs on every push to `main` that changes `providers/`. It stops with a
warning when the secret is missing, and fails when the secret does not match the public key in code.

**Rotating the key** needs a release: old binaries keep trusting the old key, so publish with the
old key until most users have upgraded, or accept that old binaries stop updating (they keep their
last good catalog).
