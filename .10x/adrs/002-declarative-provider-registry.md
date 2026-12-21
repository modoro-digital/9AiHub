# ADR-002: Declarative provider registry (TOML)

**Status:** Accepted · **Date:** 2026-12-21 · **Feature:** 9aihub-mvp

## Context
User wants big providers first and more models added in later commits. 9Router has 155 provider JS files.

## Decision
Each provider is a TOML file (`providers/*.toml`) embedded at build time (include_str) and overridable by user files in the config dir. Fields: id, name, wire format, base_url, auth kind, default headers, models (context, pricing, caps). Rust code only per wire format.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Rust code per provider | Type-safe | Every model = code PR | Slow community contribution |
| Fetch remote catalog | Always fresh | Network dependency, trust | Later, optional |

## Consequences
+ Community PRs are data-only. − Need schema validation + tests on every file.
