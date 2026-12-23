# Architect — signed-catalog (ADR-013)
Components:
- `hub-registry::catalog` (pure, no I/O): bundle types, build, sign, verify, overlay onto `Registry`.
- `hub-registry` bin `catalog-tool`: `keygen | build | sign | verify` (used by CI and the maintainer).
- `hub-server::catalog`: fetch (bounded, HTTPS-only, conditional GET), cache in `<data_dir>/catalog/`,
  background check task, `GET/PUT /api/catalog`, `POST /api/catalog/refresh`.
- `hub-store::CatalogConfig` (`[catalog] auto_update, url, public_key`).
- CLI `9aihub catalog status|update`; dashboard Settings → Model catalog card.
- `.github/workflows/catalog.yml`: build + sign + push orphan branch `catalog`.
Precedence: built-in < catalog (data fields only for existing ids; new HTTP providers added) < user files.
Failure modes: network/sig/schema/rollback/size errors → keep current catalog, record last_error, retry in 1 h.
