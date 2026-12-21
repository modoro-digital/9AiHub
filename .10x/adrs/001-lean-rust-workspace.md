# ADR-001: Lean Rust workspace with canonical IR

**Status:** Accepted
**Date:** 2026-12-21
**Feature:** 9aihub-mvp
**Author:** 10x-Team (Architect + Staff Engineer)

## Context
Clients speak OpenAI Chat, Anthropic Messages (and later Responses). Providers speak OpenAI, Anthropic, Gemini. N×M translators do not scale.

## Decision
Cargo workspace of single-purpose crates. All traffic is decoded into a canonical IR (`hub-ir`), routed, then encoded to the provider wire format; streams are translated event-by-event through IR stream events. Pure crates (ir, translate, squeeze, registry, router policy) have no I/O.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Port 9Router to Rust | Feature parity | 185K LOC, web-scrapers, ToS risk | Too large, not lean |
| Pairwise translators | Fewer abstractions | N×M growth | Unmaintainable |
| Use OpenAI format as IR | Familiar | Lossy for Anthropic thinking/cache_control | IR must be a superset |

## Consequences
+ Adding a client or provider format = one encoder/decoder pair. + Pure crates are trivially testable.
− IR must evolve carefully; lossy fields kept in `extra` maps.
**Risk:** IR gaps for exotic features → mitigation: passthrough when client and provider formats match.
