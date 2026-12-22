# ADR-011: Quota tracking per provider account and hub key

**Status:** Accepted · **Date:** 2026-12-22 · **Feature:** quota-combos

## Context
A company hub shares a few provider accounts across many people. Admins need to see how much of
each account's quota is left and when it resets, and the router should stop sending traffic to an
account that is out of quota until it resets, instead of discovering it through 429s. We must not
spend money to find out, must not read vendor subscription OAuth tokens and must not scrape web
dashboards.

## Decision
Three sources, in priority order:
1. **Rate-limit response headers** that providers already return on normal requests, parsed
   passively in the proxy after every upstream response: OpenAI-style `x-ratelimit-{limit,remaining,reset}-*`
   (OpenAI, Groq, xAI, Together, DigitalOcean, … — any suffix), Anthropic `anthropic-ratelimit-*`,
   and the plain `X-RateLimit-*` that OpenRouter sends on its own 429s. Reset values may be a
   duration (`6m0s`, `7.66s`), seconds, a Unix timestamp (s or ms) or RFC 3339; all are normalised
   to "resets in". Pure parser in `hub-router::quota`.
2. **Documented, free key-info endpoints**, opt-in (`[quota] probe_key_info = true`), cached
   10 minutes, fetched only when the admin opens the Quota page or presses Refresh:
   OpenRouter `GET /api/v1/key`, DeepSeek `GET /user/balance`. Display only.
3. **Manual limits** in `[quota.accounts.<id>]` / `[quota.providers.<id>]` (daily/monthly
   requests, daily/monthly tokens, monthly USD budget, reset hour, monthly reset day, IANA
   timezone), counted from the hub's own request log (in-memory counters seeded from SQLite).
   CLI Bridge accounts only ever use this source.

Router integration reuses the existing health state, not a parallel mechanism: a header window with
`remaining = 0` sets the account+model cooldown (`RateLimit` class) until its reset (cap 25 h); an
exhausted manual limit sets an account-level `quota_until` checked exactly where credential
cooldowns are. Accounts at ≥ 90 % of a known window are rotated to the back of their provider's
account list (deprioritised, not skipped). `AccountHealth` gains `quota_used_pct`,
`quota_reset_ms`, `quota_source` and the state `exhausted`, so the existing `health` SSE event
carries the signal.

API: `GET /api/quota` (owner; accounts + hub keys + config), `PUT /api/quota/config` (owner),
`POST /api/quota/refresh` (owner; key-info probe), `GET /api/me/quota` (any account; its own hub
keys only), `GET /view/api/quota` (viewer; accounts without labels/ids, no hub keys). No key
material is ever returned.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Probe each provider with a tiny request | Works everywhere | Costs money, pollutes usage | Never spend to measure |
| Separate quota block list in the router | Simple to reason about | Two cooldown systems drift | Spec: integrate with health |
| Scrape dashboards / read CLI OAuth tokens | Real subscription numbers | ToS + security risk | Explicitly forbidden |

## Consequences
+ Real numbers for OpenAI/Anthropic/Groq-style providers at zero cost; manual limits for the rest.
− Header data is only as fresh as the last request; manual counts can overshoot by in-flight requests.
− Fallback attempts that failed before the final one are not logged, so manual counts are approximate.
