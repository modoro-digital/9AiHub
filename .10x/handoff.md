# Handoff
**To:** maintainer (signed-catalog, ADR-013). PR from claude/signed-catalog.
Before signed updates work: (1) `cargo run -p hub-registry --bin catalog-tool -- keygen`,
(2) add secret `CATALOG_SIGNING_KEY`, (3) set `CATALOG_PUBLIC_KEY` in crates/hub-registry/src/catalog.rs,
then run the Catalog workflow once. Runbook: docs/catalog.md.
