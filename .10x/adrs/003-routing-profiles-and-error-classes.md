# ADR-003: Profiles + two-class error classification

**Status:** Accepted · **Date:** 2026-12-21 · **Feature:** 9aihub-mvp

## Context
Fallback must be reliable without hiding upstream errors. Lesson from 9Router: cooling an account for a request-caused 400 removes healthy credentials and masks the real error.

## Decision
Model names `hub/<profile>` select a Profile (ordered tiers of `provider/model` candidates). Errors classify as: `Credential` (401/403/402/429/quota text → cooldown account, honor Retry-After, exp backoff ≤ 4 min), `Transient` (5xx/timeout/connect → short cooldown, try next), `Request` (other 4xx incl. context overflow → no cooldown; try next candidate only if capability-related, else return upstream error verbatim). Fallback only before first byte is streamed to client.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| 9Router-style "combos" | Proven | Users must hand-build | Profiles ship sane defaults |
| Retry same account | Simple | Hammers rate-limited key | Bad citizen |

## Consequences
+ Explainable route reasons. − Mid-stream failure surfaces as error (by design).
