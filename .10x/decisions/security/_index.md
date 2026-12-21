# Security index
Principles: local-only by default; provider secrets never leave keychain/0600 file except to their own provider origin; the admin surface is separate from the client surface; untrusted content must never crash the hub.
Active: [9aihub-mvp](9aihub-mvp.md) · Review: [2026-12-21 security review](../../reviews/2026-12-21-security-review.md)
- [remote-accounts](remote-accounts.md): ADR-008 threats → controls → tests (nothing anonymous on the public host)
