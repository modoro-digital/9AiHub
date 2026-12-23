# SDE — signed-catalog (ADR-013)
Built:
- `crates/hub-registry/src/catalog.rs`: Envelope (deny_unknown_fields), `build`, `SecretKey::sign`,
  `verify` (size → sig → JSON → schema → per-provider validate, invalid entries skipped),
  `check_sequence`, `Registry::apply_catalog` (data fields only; new HTTPS/loopback providers; bridges
  ignored), `Registry::with_catalog_and_overrides`. `CATALOG_PUBLIC_KEY = ""` placeholder.
- `crates/hub-registry/build.rs`: `BUILTIN_SEQUENCE` = committer time of last `providers/` commit
  (`NINEAIHUB_BUILTIN_CATALOG_SEQ` override, 0 without git e.g. Docker).
- `crates/hub-registry/src/bin/catalog-tool.rs`: keygen | public-key | embedded-key | build | sign | verify.
- `crates/hub-store/src/catalog.rs`: `[catalog]` config, env override, URL rules.
- `crates/hub-server/src/catalog.rs`: fetch (redirect policy https-only, 20 s, bounded streaming),
  cache + state.json (atomic writes), runtime, background task (20 s after start, hourly tick,
  24 h / 1 h-after-failure), handlers. `AppState::reload_registry` now includes the catalog.
- CLI `9aihub catalog status|update`; `registry()` in the CLI uses the cached catalog; doctor line.
- Dashboard: `components/settings/CatalogSection.tsx`, api/queries/types, mock.
- `.github/workflows/catalog.yml` (orphan `catalog` branch, skip with warning without secret).
Deviations: none from ADR-013. Docker: release passes NINEAIHUB_BUILTIN_CATALOG_SEQ as a build arg (no .git in the context); local `docker build` without it reports 0.
README translations in docs/i18n not updated.
