# Security — signed-catalog (ADR-013)
Threats → mitigations:
- Repo/branch takeover or TLS MITM serving a forged catalog → Ed25519 signature over raw bytes,
  key embedded in binary; checked before parsing.
- Replay of an old signed catalog (price rollback) → sequence must be ≥ cached; equal = no-op;
  catalog not newer than the build is ignored.
- Signing key leak → attacker can change data and add new providers but cannot change base_url /
  auth / headers / path / wire of existing providers (no key exfiltration), cannot add/alter
  cli-bridge providers (no code execution), new providers need https:// (or loopback) base_url,
  user files win. Rotation requires a release (documented).
- DoS via huge body → 4 MiB / 1 KiB limits enforced while streaming plus Content-Length precheck;
  20 s timeout; ≤3 redirects, https only.
- Cache tampering on disk → re-verified on every start; bad cache ignored.
- Privacy → no identifiers, generic UA, no query, opt-out, env override; status/refresh owner-only
  (`/api/*` admin group).
- Secret handling in CI → secret only read from env in the sign step; tool never accepts it as an
  argument; workflow verifies against the embedded key and fails on mismatch.
Residual: GitHub raw availability; clock skew in commit time (catalog ignored, not harmful).
