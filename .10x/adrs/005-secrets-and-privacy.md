# ADR-005: Secrets in OS keychain, metadata-only logs

**Status:** Accepted · **Date:** 2026-12-21 · **Feature:** 9aihub-mvp

## Decision
API keys stored via `keyring` (fallback: file with 0600 perms when no keychain, e.g. headless Linux, with warning). SQLite stores request metadata only. Bind 127.0.0.1; clients authenticate with a generated local key (`sk-hub-…`), admin API requires the same key. Never handle vendor subscription OAuth tokens.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Keys in config file | Simple | Plaintext secrets | Only as fallback |
| Encrypted SQLite | Portable | Key management problem | Keychain is native |
