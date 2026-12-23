# 2026-12-23 — signed-catalog QA + security review
QA: see decisions/qa/signed-catalog.md. All workspace tests, clippy -D warnings, fmt, cargo-deny
(bans, licenses, sources, advisories) and the desktop typecheck/lint/build pass.
Security: see decisions/security/signed-catalog.md. No High/Medium findings open. Low: a local `docker build`
without the build arg reports builtin version 0 (an older cached catalog could apply after an
upgrade until the next check); release images get the arg.
