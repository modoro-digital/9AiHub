# Quota tracking

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.

The **Quota** page shows, for every provider account (API key) and every hub key, how much of its
quota is used, when it resets, and where the number comes from. When an account is out of quota,
the router skips it until it resets and moves on to the next account or target. Design notes:
[ADR-011](../.10x/adrs/011-quota-tracking.md).

## Where the numbers come from

The hub never sends a request just to measure quota, never reads vendor subscription OAuth
tokens and never scrapes web dashboards. It uses three sources, in this order:

### 1. Rate-limit headers (automatic)

Many providers return rate-limit headers on every normal response. The hub reads them passively
after each upstream call. Nothing to configure.

| Header family | Providers | Notes |
|---|---|---|
| `x-ratelimit-{limit,remaining,reset}-{requests,tokens,…}` | OpenAI, Groq, and other OpenAI-style APIs that send them (xAI, Together, DigitalOcean, …) | Resets as durations (`6m0s`, `2m59.56s`), seconds or Unix timestamps. Groq's requests window is per day; tokens are per minute. |
| `anthropic-ratelimit-{requests,tokens,input-tokens,output-tokens}-{limit,remaining,reset}` | Anthropic | Resets in RFC 3339. Token counts are rounded by Anthropic. |
| `X-RateLimit-{Limit,Remaining,Reset}` | OpenRouter | Sent only on OpenRouter's own `429` responses (reset in Unix ms). |

Header windows are per account **and model**, because most providers limit per model. When a
window reaches `remaining = 0`, that account is parked for that model until the window resets
(at most 25 hours), using the same cooldown the router already applies to `429`s. Accounts at
90 % or more of a window go to the back of their provider's rotation.

Header data is only as fresh as the last request through that account.

### 2. Key-info endpoints (opt-in)

Turn on **Check key info** on the Quota page (or `probe_key_info = true` in `[quota]`) to read
the documented key endpoints of:

- **OpenRouter:** `GET /api/v1/key`: credit limit, remaining credit, reset period, daily and
  monthly usage, and free-model daily requests.
- **DeepSeek:** `GET /user/balance`: account balance by currency.

These calls do not run inference. They are made only when you open the Quota page or press
**Refresh**, cached for 10 minutes, and skipped for accounts with a custom base URL. The figures
are shown for information. Routing does not use them.

### 3. Manual limits (everything else)

For providers that send nothing useful (Gemini, Cerebras, CLI Bridge subscriptions, most local
servers), enter the limits yourself. The hub counts usage from its own request log.

In the dashboard: **Quota › Set limits** on an account. In `config.toml`:

```toml
[quota]
probe_key_info = false

# One account, by its id (the `id` field in `GET /api/quota`). Wins over the provider entry.
# The dashboard dialog writes these for you.
[quota.accounts.acc_gemini_work]
daily_requests = 250
reset_hour = 0                    # local hour (0-23) at which daily windows reset
timezone = "America/Los_Angeles"  # IANA name; default is this machine's timezone

# Every account of a provider.
[quota.providers.deepseek]
monthly_usd = 30.0
reset_day = 1                     # day of month (1-28) at which monthly windows reset
```

| Field | Meaning |
|---|---|
| `daily_requests`, `monthly_requests` | Requests the hub sent through the account |
| `daily_tokens`, `monthly_tokens` | Input + output tokens |
| `monthly_usd` | Spend, from the hub's own price table |
| `reset_hour` | Hour (0–23) when daily windows reset. Default `0` |
| `reset_day` | Day (1–28) when monthly windows reset. Default `1` |
| `timezone` | IANA timezone for the resets. Default: this machine's |

When a manual limit is reached, the account is skipped until the window resets. The route reason
says so, for example `deepseek key 'work' quota exhausted (monthly budget $30.00/$30.00), resets in 812345s`.
Raising or removing the limit lifts the block immediately.

Where the provider's catalog lists a free tier (for example OpenRouter's 50 free-model requests a
day), the limits dialog suggests it as a starting value.

**CLI Bridge** accounts only ever use manual limits. The hub shows what it has counted itself,
not what is left on your subscription.

Manual counts are approximate: fallback attempts that failed before the final one are not
logged, and requests already in flight can overshoot a limit by a few.

## Hub keys

Hub keys (`sk-hub-u-…`) already have their own caps (see [remote-access.md](remote-access.md)).
The Quota page lists them with the same bars and reset countdowns. A basic account sees only its
own keys under **My quota**.

## Status and badges

| Status | When |
|---|---|
| `ok` | Below 80 % of every known window |
| `warning` | 80 % or more of any window |
| `exhausted` | A window is used up; the account is skipped until the reset |
| `unknown` | No headers seen yet and no manual limit |

Provider cards, the provider drawer and the Health page show a badge once an account passes
50 %. The `health` live event carries `quota_used_pct`, `quota_reset_ms` and `quota_source` per
account, and its `state` becomes `exhausted` while a manual limit blocks the account.

## API

| Endpoint | Who | What |
|---|---|---|
| `GET /api/quota` | Owner | Accounts, hub keys and the `[quota]` config |
| `PUT /api/quota/config` | Owner | Replace `[quota]`; `400` on unknown account or provider ids, bad timezone or out-of-range values |
| `POST /api/quota/refresh` | Owner | Re-read key-info endpoints (when enabled) and recount |
| `GET /api/me/quota` | Any signed-in account | Only the caller's own hub keys |
| `GET /view/api/quota` | View-only link | Accounts without ids, labels, key info or limits; no hub keys |

No response ever includes key material.
