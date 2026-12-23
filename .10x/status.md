# Status
**Phase:** 6 — Delivery prepared (PR open, awaiting review/merge). Updated 2026-12-21.
**Approved:** user 2026-12-21 (MIT, desktop in MVP, port 31391, CLI Bridge deferred to v0.2).

- [x] Phases 0–3: spec, ADR-001..005, plans
- [x] Phase 4: all crates, CLI, desktop app (286 tests pass)
- [x] Phase 5: QA + security reviews; all Critical/High/Medium findings fixed
- [x] Phase 6: CI + release workflows, docs, runbook
- [x] Post-MVP UX: Chat, 22 providers, Connect v2 (14 clients + model mapping), Usage analytics + live flow (316 tests)
- [x] First CI run on GitHub, release v0.1.0 published
- [x] v0.2 batch 1: /v1/responses + Codex auto (ADR-006), web dashboard + viewer (ADR-007); 349 tests
- [ ] v0.2: /v1/responses (Codex auto), CLI Bridge, more cheap providers, headless web UI
Open low items: concurrent budget overshoot; SSRF note for base_url in SECURITY.md.

## signed-catalog (ADR-013) — 2026-12-23
- [x] Design: ADR-013, architect/signed-catalog.md
- [ ] Implementation: hub-registry catalog + tool, hub-server fetch/cache/API, CLI, dashboard, workflow
- [ ] Verification: tests (sig ok/bad/tampered, rollback, overlay precedence, new provider, offline cache, size limit, config)
- [ ] Docs: docs/catalog.md, README, CHANGELOG
