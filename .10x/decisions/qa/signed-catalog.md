# QA — signed-catalog (ADR-013)
Unit (hub-registry catalog): fixture key (RFC 8032 vector 1), roundtrip of the full 118-provider
catalog (overlay is a no-op), bad signature, malformed/oversized sig, tampered bytes, non-JSON,
size limit, strict envelope (unknown field), schema 2, bad source_commit, invalid entries skipped,
rollback, connection fields kept, new provider https-only, bridges ignored, user files win.
Unit (hub-store): config defaults/parsing, URL and key rules.
Integration (hub-server tests/catalog.rs, wiremock): disabled without key (409), refresh applies,
no identifiers in request, ETag 304, tampered → 502 + kept, rollback → 502 + kept, oversize → 502,
PUT auto_update saved, offline restart uses cache, tampered cache ignored, user file wins,
catalog older than build not applied.
Not covered by automated tests: the GitHub workflow end-to-end (simulated locally against a bare
repo), real raw.githubusercontent.com ETag behaviour, dashboard rendering in a browser.
