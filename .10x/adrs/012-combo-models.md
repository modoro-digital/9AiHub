# ADR-012: Combo models (user-named model aliases)

**Status:** Accepted · **Date:** 2026-12-22 · **Feature:** quota-combos

## Context
ADR-003 chose built-in profiles over 9Router-style hand-built combos as the default. Users still
want their own short names (`my-coder`) that map to an ordered list of `provider/model` targets,
callable from any client without the `hub/` prefix.

## Decision
A combo is stored in `[[router.combos]]` (`name`, `description`, `strategy`, `targets` with optional
`weight`) and resolved by the router into the same target groups a profile tier produces, so
capability/context checks, account rotation, cooldowns, quota and budgets apply unchanged.
Strategies: `fallback` (listed order), `round-robin` (weighted rotation of the start target, the
rest follow in order as fallbacks), `cheapest-first` (registry price, unknown last).
Clients call it as `my-coder` or `hub/my-coder`; it is listed in `/v1/models`, `/api/models` and
model pickers. Names: `[a-z0-9][a-z0-9._-]{0,63}`, must not equal a profile id, a provider id or a
catalog model id, and must not start with `hub`. Up to 16 targets, weight 1–100.

Hub-key allowlists apply to the resolved targets: a key may use a combo when the combo name
matches its allowlist, and then only the targets whose `provider/model` also match it, unless the
allowlist names the combo exactly (an explicit grant of the whole combo). Globs like `*` never
grant targets implicitly beyond what they match.

CRUD: `GET/POST /api/combos`, `PUT/DELETE /api/combos/{name}`, `POST /api/combos/{name}/test`
(owner only), CLI `9aihub combo add|list|rm` (admin API when the hub runs, config file otherwise).

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Make combos plain profiles | No new type | Profiles need `hub/` prefix and tiers; UI clutter | Separate list, same resolution |
| Separate routing path for combos | Freedom | Duplicated fallback logic | Spec: reuse profile machinery |

## Consequences
+ One routing path; combos get every router feature for free.
− Name validation must be re-checked when providers are added (a new provider id may shadow a combo;
  the combo wins for bare names because it is checked first).
