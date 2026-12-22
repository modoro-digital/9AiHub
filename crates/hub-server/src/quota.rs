//! Quota tracking (ADR-011): passive header observation, manual limits counted from
//! the request log, opt-in key-info probes, and the `/api/quota` endpoints.
//!
//! Never makes a paid call: headers come from responses the hub already received;
//! key-info endpoints are free, documented, opt-in and cached. Vendor subscription
//! tokens and web dashboards are never touched. No key material is returned.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use hub_router::{Attempt, ManualQuota};
use hub_store::{Account, AccountUsage, ManualLimits, QuotaConfig, QuotaWindows, UserRole};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::admin::store_err;
use crate::auth::Principal;
use crate::state::AppState;
use crate::util::{api_error, now_ms};

type St = State<Arc<AppState>>;

/// Use at or above this percentage shows a warning.
pub const WARN_AT_PCT: f64 = 80.0;
/// Key-info results are reused for this long.
const KEY_INFO_TTL: Duration = Duration::from_secs(600);
const KEY_INFO_TIMEOUT: Duration = Duration::from_secs(8);

// ------------------------------------------------------------- headers

/// Feed the rate-limit headers of an upstream response to the router.
pub(crate) fn observe_headers(st: &AppState, a: &Attempt, headers: &reqwest::header::HeaderMap) {
    let pairs = headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str(), v)));
    let windows = hub_router::parse_rate_limit_headers(pairs, now_ms());
    if !windows.is_empty() {
        st.router
            .observe_rate_limits(&a.account_id, &a.model, &windows, Instant::now());
    }
}

// --------------------------------------------------------- manual limits

#[derive(Debug, Clone)]
struct Counter {
    limits: ManualLimits,
    windows: QuotaWindows,
    day: AccountUsage,
    month: AccountUsage,
}

/// One limit line: `daily requests 37 / 100`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct QuotaLine {
    pub name: &'static str,
    /// `requests`, `tokens` or `usd`.
    pub unit: &'static str,
    pub used: f64,
    pub limit: f64,
    pub used_pct: f64,
    pub reset_at_ms: i64,
}

fn line(name: &'static str, unit: &'static str, used: f64, limit: f64, reset: i64) -> QuotaLine {
    let pct = if limit <= 0.0 {
        100.0
    } else {
        (used / limit * 100.0).max(0.0)
    };
    QuotaLine {
        name,
        unit,
        used,
        limit,
        used_pct: (pct * 10.0).round() / 10.0,
        reset_at_ms: reset,
    }
}

fn manual_lines(c: &Counter) -> Vec<QuotaLine> {
    let l = &c.limits;
    let w = &c.windows;
    let mut out = Vec::new();
    if let Some(n) = l.daily_requests {
        out.push(line(
            "daily requests",
            "requests",
            c.day.requests as f64,
            n as f64,
            w.day_end_ms,
        ));
    }
    if let Some(n) = l.monthly_requests {
        out.push(line(
            "monthly requests",
            "requests",
            c.month.requests as f64,
            n as f64,
            w.month_end_ms,
        ));
    }
    if let Some(n) = l.daily_tokens {
        out.push(line(
            "daily tokens",
            "tokens",
            c.day.tokens as f64,
            n as f64,
            w.day_end_ms,
        ));
    }
    if let Some(n) = l.monthly_tokens {
        out.push(line(
            "monthly tokens",
            "tokens",
            c.month.tokens as f64,
            n as f64,
            w.month_end_ms,
        ));
    }
    if let Some(u) = l.monthly_usd {
        out.push(line(
            "monthly budget",
            "usd",
            c.month.cost_usd,
            u,
            w.month_end_ms,
        ));
    }
    out
}

/// Router state for a set of lines at `now_ms`. Exhausted when any line is at its
/// limit; the block lasts until the last exhausted line resets.
pub(crate) fn manual_quota(lines: &[QuotaLine], now_ms: i64) -> Option<ManualQuota> {
    let top = lines
        .iter()
        .max_by(|a, b| a.used_pct.total_cmp(&b.used_pct))?;
    let exhausted: Vec<&QuotaLine> = lines.iter().filter(|l| l.used >= l.limit).collect();
    let (reset, detail) = match exhausted.iter().max_by_key(|l| l.reset_at_ms) {
        Some(last) => (
            last.reset_at_ms,
            exhausted
                .iter()
                .map(|l| fmt_line(l))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        None => (top.reset_at_ms, fmt_line(top)),
    };
    Some(ManualQuota {
        used_fraction: top.used_pct / 100.0,
        resets_in: Duration::from_millis(u64::try_from((reset - now_ms).max(0)).unwrap_or(0)),
        exhausted: !exhausted.is_empty(),
        detail,
    })
}

fn fmt_line(l: &QuotaLine) -> String {
    if l.unit == "usd" {
        format!("{} ${:.2}/${:.2}", l.name, l.used, l.limit)
    } else {
        format!("{} {}/{}", l.name, l.used as u64, l.limit as u64)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct KeyInfo {
    pub fetched_at_ms: i64,
    /// Credit limit of the key in USD (OpenRouter `limit`; `None` = unlimited).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit_limit_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit_remaining_usd: Option<f64>,
    /// `daily` / `weekly` / `monthly` (OpenRouter `limit_reset`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit_reset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_daily_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_monthly_usd: Option<f64>,
    /// OpenRouter `:free` model requests today.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_requests_limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_requests_remaining: Option<u64>,
    /// DeepSeek balances (`currency`, `total`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub balances: Vec<Balance>,
    /// DeepSeek `is_available`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Balance {
    pub currency: String,
    pub total: f64,
}

/// Per-process quota state.
#[derive(Default)]
pub struct QuotaTracker {
    counters: Mutex<HashMap<String, Counter>>,
    key_info: Mutex<HashMap<String, KeyInfo>>,
    key_info_at: Mutex<HashMap<String, Instant>>,
}

impl QuotaTracker {
    /// Recompute an account's manual quota from the request log and push it to the
    /// router. Returns the lines (empty when no manual limit applies).
    pub(crate) fn refresh(
        &self,
        st: &AppState,
        acc: &Account,
        cfg: &QuotaConfig,
    ) -> Vec<QuotaLine> {
        let Some((limits, _)) = cfg.limits_for(&acc.id, &acc.provider) else {
            if self.counters.lock().remove(&acc.id).is_some() {
                st.router.set_manual_quota(&acc.id, None, Instant::now());
            }
            return Vec::new();
        };
        let now = now_ms();
        let Ok(windows) = limits.windows(jiff::Timestamp::now()) else {
            return Vec::new();
        };
        let c = match seed(st, &acc.id, limits.clone(), windows) {
            Some(c) => c,
            None => return Vec::new(),
        };
        let lines = manual_lines(&c);
        st.router
            .set_manual_quota(&acc.id, manual_quota(&lines, now), Instant::now());
        self.counters.lock().insert(acc.id.clone(), c);
        lines
    }

    /// Refresh every account (startup and after a config change).
    pub(crate) fn refresh_all(&self, st: &AppState) {
        let cfg = st.config.read().quota.clone();
        let accounts = st.accounts();
        let ids: Vec<&str> = accounts.iter().map(|a| a.id.as_str()).collect();
        self.counters
            .lock()
            .retain(|k, _| ids.contains(&k.as_str()));
        for a in &accounts {
            self.refresh(st, a, &cfg);
        }
    }

    /// Count one logged request (called after it was written to SQLite).
    pub(crate) fn on_record(&self, st: &AppState, log: &hub_store::RequestLog) {
        let Some(id) = log.account_id.as_deref() else {
            return;
        };
        let Some(acc) = st.account(id) else {
            return;
        };
        let cfg = st.config.read().quota.clone();
        let Some((limits, _)) = cfg.limits_for(&acc.id, &acc.provider) else {
            return;
        };
        let Ok(windows) = limits.windows(jiff::Timestamp::now()) else {
            return;
        };
        let mut map = self.counters.lock();
        let fresh = match map.get_mut(id) {
            Some(c) if c.windows == windows && &c.limits == limits => {
                let tokens = log.input_tokens + log.output_tokens;
                for u in [&mut c.day, &mut c.month] {
                    u.requests += 1;
                    u.tokens += tokens;
                    if log.cost_usd.is_finite() {
                        u.cost_usd += log.cost_usd;
                    }
                }
                c.clone()
            }
            // New window or new limits: the row is already in SQLite, so reseed.
            _ => match seed(st, id, limits.clone(), windows) {
                Some(c) => {
                    map.insert(id.to_string(), c.clone());
                    c
                }
                None => return,
            },
        };
        drop(map);
        let lines = manual_lines(&fresh);
        st.router
            .set_manual_quota(id, manual_quota(&lines, now_ms()), Instant::now());
    }

    fn lines(&self, id: &str) -> Option<Vec<QuotaLine>> {
        self.counters.lock().get(id).map(manual_lines)
    }
}

fn seed(st: &AppState, id: &str, limits: ManualLimits, windows: QuotaWindows) -> Option<Counter> {
    let q = |a, b| st.store.account_usage_between(id, a, b);
    match (
        q(windows.day_start_ms, windows.day_end_ms),
        q(windows.month_start_ms, windows.month_end_ms),
    ) {
        (Ok(day), Ok(month)) => Some(Counter {
            limits,
            windows,
            day,
            month,
        }),
        (Err(e), _) | (_, Err(e)) => {
            tracing::warn!(account = id, error = %e, "cannot count account usage");
            None
        }
    }
}

// ------------------------------------------------------------- key info

/// Documented, free key-info endpoint for a provider (ADR-011):
/// - OpenRouter `GET /api/v1/key` <https://openrouter.ai/docs/api/api-reference/api-keys/get-current-key>
/// - DeepSeek `GET /user/balance` <https://api-docs.deepseek.com/api/get-user-balance>
fn key_info_url(provider: &hub_registry::Provider) -> Option<String> {
    let base = provider.base_url.trim_end_matches('/');
    let base = base.strip_suffix("/v1").unwrap_or(base);
    match provider.id.as_str() {
        "openrouter" => Some(format!("{base}/v1/key")),
        "deepseek" => Some(format!("{base}/user/balance")),
        _ => None,
    }
}

/// Whether a key-info probe exists for this provider id.
pub fn has_key_info(provider: &str) -> bool {
    matches!(provider, "openrouter" | "deepseek")
}

fn num(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Parse a key-info response body.
pub(crate) fn parse_key_info(provider: &str, v: &serde_json::Value, at_ms: i64) -> KeyInfo {
    let mut k = KeyInfo {
        fetched_at_ms: at_ms,
        ..Default::default()
    };
    match provider {
        "openrouter" => {
            let d = &v["data"];
            k.credit_limit_usd = num(&d["limit"]);
            k.credit_remaining_usd = num(&d["limit_remaining"]);
            k.credit_reset = d["limit_reset"].as_str().map(str::to_string);
            k.usage_usd = num(&d["usage"]);
            k.usage_daily_usd = num(&d["usage_daily"]);
            k.usage_monthly_usd = num(&d["usage_monthly"]);
            let f = &d["free_model_daily_requests"];
            k.free_requests_limit = f["limit"].as_u64();
            k.free_requests_remaining = f["remaining"].as_u64();
        }
        "deepseek" => {
            k.available = v["is_available"].as_bool();
            k.balances = v["balance_infos"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|b| {
                            Some(Balance {
                                currency: b["currency"].as_str()?.to_string(),
                                total: num(&b["total_balance"])?,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
        }
        _ => {}
    }
    k
}

async fn probe(st: &Arc<AppState>, acc: &Account, force: bool) -> Option<KeyInfo> {
    let registry = st.registry();
    let provider = registry.get(&acc.provider)?;
    let url = key_info_url(provider)?;
    // A custom base URL may be a different service: do not send the key elsewhere.
    if acc
        .base_url
        .as_deref()
        .is_some_and(|b| !b.trim().is_empty())
    {
        return None;
    }
    if !force {
        let fresh = st
            .quota
            .key_info_at
            .lock()
            .get(&acc.id)
            .is_some_and(|t| t.elapsed() < KEY_INFO_TTL);
        if fresh {
            return st.quota.key_info.lock().get(&acc.id).cloned();
        }
    }
    let secret = st.secret(&acc.id)?;
    let at = now_ms();
    let res = st
        .client_for(&url)
        .get(&url)
        .bearer_auth(secret)
        .timeout(KEY_INFO_TIMEOUT)
        .send()
        .await;
    let info = match res {
        Ok(r) if r.status().is_success() => match r.json::<serde_json::Value>().await {
            Ok(v) => parse_key_info(&acc.provider, &v, at),
            Err(e) => KeyInfo {
                fetched_at_ms: at,
                error: Some(format!("invalid response: {e}")),
                ..Default::default()
            },
        },
        Ok(r) => KeyInfo {
            fetched_at_ms: at,
            error: Some(format!("HTTP {}", r.status().as_u16())),
            ..Default::default()
        },
        Err(e) => KeyInfo {
            fetched_at_ms: at,
            error: Some(crate::util::scrub(&e.to_string())),
            ..Default::default()
        },
    };
    st.quota
        .key_info
        .lock()
        .insert(acc.id.clone(), info.clone());
    st.quota
        .key_info_at
        .lock()
        .insert(acc.id.clone(), Instant::now());
    Some(info)
}

// ------------------------------------------------------------------ views

#[derive(Debug, Clone, Serialize)]
pub struct WindowView {
    pub model: String,
    pub name: String,
    pub limit: Option<u64>,
    pub remaining: Option<u64>,
    pub used_pct: Option<f64>,
    pub reset_at_ms: Option<i64>,
    pub observed_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManualView {
    pub limits: ManualLimits,
    /// The limits come from `[quota.providers.<id>]`.
    pub inherited: bool,
    pub lines: Vec<QuotaLine>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Suggested {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_requests: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountQuotaView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    pub provider: String,
    pub provider_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub enabled: bool,
    /// `ok`, `warning` (≥ 80 %), `exhausted` or `unknown`.
    pub status: &'static str,
    /// `headers`, `manual`, `key_info` or `none`.
    pub source: &'static str,
    pub used_pct: Option<f64>,
    pub reset_at_ms: Option<i64>,
    pub windows: Vec<WindowView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual: Option<ManualView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_info: Option<KeyInfo>,
    /// A key-info probe exists for this provider (`probe_key_info` opt-in).
    pub key_info_supported: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested: Option<Suggested>,
    /// CLI Bridge account: only hub-counted usage is shown.
    pub bridge: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyQuotaView {
    pub key_id: String,
    pub name: String,
    pub prefix: String,
    pub username: Option<String>,
    pub status: &'static str,
    pub used_pct: Option<f64>,
    pub reset_at_ms: Option<i64>,
    pub lines: Vec<QuotaLine>,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuotaDoc {
    pub warn_at_pct: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<QuotaConfig>,
    pub accounts: Vec<AccountQuotaView>,
    pub keys: Vec<KeyQuotaView>,
}

fn status_of(used: Option<f64>, exhausted: bool) -> &'static str {
    match used {
        _ if exhausted => "exhausted",
        Some(u) if u >= 100.0 => "exhausted",
        Some(u) if u >= WARN_AT_PCT => "warning",
        Some(_) => "ok",
        None => "unknown",
    }
}

fn account_views(st: &AppState, key_infos: &HashMap<String, KeyInfo>) -> Vec<AccountQuotaView> {
    let now = Instant::now();
    let wall = now_ms();
    let cfg = st.config.read().quota.clone();
    let snaps: HashMap<String, hub_router::AccountQuotaSnapshot> = st
        .router
        .quota_snapshot(now)
        .into_iter()
        .map(|s| (s.account_id.clone(), s))
        .collect();
    let registry = st.registry();
    let at = |ms: Option<u64>| ms.map(|m| wall + i64::try_from(m).unwrap_or(i64::MAX / 2));
    st.accounts()
        .into_iter()
        .map(|a| {
            let provider = registry.get(&a.provider);
            let snap = snaps.get(&a.id);
            let windows: Vec<WindowView> = snap
                .map(|s| {
                    s.windows
                        .iter()
                        .map(|w| WindowView {
                            model: w.model.clone(),
                            name: w.name.clone(),
                            limit: w.limit,
                            remaining: w.remaining,
                            used_pct: w.used_pct,
                            reset_at_ms: at(w.reset_in_ms),
                            observed_at_ms: wall - i64::try_from(w.observed_ago_ms).unwrap_or(0),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let manual = cfg
                .limits_for(&a.id, &a.provider)
                .map(|(l, inherited)| ManualView {
                    limits: l.clone(),
                    inherited,
                    lines: st.quota.lines(&a.id).unwrap_or_default(),
                });
            let key_info = key_infos.get(&a.id).cloned();
            // Headers first, then manual, then key info.
            let top_window = windows
                .iter()
                .filter(|w| w.used_pct.is_some())
                .max_by(|x, y| {
                    x.used_pct
                        .unwrap_or(0.0)
                        .total_cmp(&y.used_pct.unwrap_or(0.0))
                });
            let top_line = manual.as_ref().and_then(|m| {
                m.lines
                    .iter()
                    .max_by(|x, y| x.used_pct.total_cmp(&y.used_pct))
            });
            let ki_pct = key_info.as_ref().and_then(|k| {
                match (k.credit_limit_usd, k.credit_remaining_usd) {
                    (Some(l), Some(r)) if l > 0.0 => Some(((1.0 - r / l) * 1000.0).round() / 10.0),
                    _ => None,
                }
            });
            let mut source = "none";
            let mut used: Option<f64> = None;
            let mut reset: Option<i64> = None;
            if let Some(w) = top_window {
                source = "headers";
                used = w.used_pct;
                reset = w.reset_at_ms;
            }
            if let Some(l) = top_line {
                if used.is_none_or(|u| l.used_pct > u) {
                    if used.is_none() {
                        source = "manual";
                    }
                    used = Some(l.used_pct);
                    reset = Some(l.reset_at_ms);
                }
            }
            if used.is_none() {
                if let Some(p) = ki_pct {
                    source = "key_info";
                    used = Some(p);
                }
            }
            let exhausted = snap.is_some_and(|s| s.exhausted);
            let suggested = provider
                .and_then(|p| p.free_tier.as_ref())
                .filter(|f| f.available)
                .map(|f| Suggested {
                    daily_requests: f.requests_per_day,
                    daily_tokens: f.tokens_per_day,
                    notes: f.notes.clone(),
                });
            AccountQuotaView {
                account_id: Some(a.id.clone()),
                provider: a.provider.clone(),
                provider_name: provider
                    .map(|p| p.name.clone())
                    .unwrap_or(a.provider.clone()),
                label: Some(a.label.clone()),
                enabled: a.enabled,
                status: status_of(used, exhausted),
                source,
                used_pct: used,
                reset_at_ms: reset,
                windows,
                manual,
                key_info,
                key_info_supported: has_key_info(&a.provider),
                suggested,
                bridge: provider.is_some_and(|p| p.is_bridge()),
            }
        })
        .collect()
}

fn key_quota(st: &AppState, keys: Vec<hub_store::ApiKey>) -> hub_store::Result<Vec<KeyQuotaView>> {
    Ok(crate::keys::key_views(st, keys)?
        .into_iter()
        .map(|v| {
            let l = &v.key.limits;
            let mut lines = Vec::new();
            if let Some(n) = l.daily_tokens {
                lines.push(line(
                    "daily tokens",
                    "tokens",
                    v.usage.today.tokens() as f64,
                    n as f64,
                    v.resets.day_ms,
                ));
            }
            if let Some(n) = l.monthly_tokens {
                lines.push(line(
                    "monthly tokens",
                    "tokens",
                    v.usage.month.tokens() as f64,
                    n as f64,
                    v.resets.month_ms,
                ));
            }
            if let Some(u) = l.daily_usd {
                lines.push(line(
                    "daily cost",
                    "usd",
                    v.usage.today.cost_usd,
                    u,
                    v.resets.day_ms,
                ));
            }
            if let Some(u) = l.monthly_usd {
                lines.push(line(
                    "monthly cost",
                    "usd",
                    v.usage.month.cost_usd,
                    u,
                    v.resets.month_ms,
                ));
            }
            let top = lines
                .iter()
                .max_by(|a, b| a.used_pct.total_cmp(&b.used_pct));
            let used = top.map(|t| t.used_pct);
            KeyQuotaView {
                key_id: v.key.id.clone(),
                name: v.key.name.clone(),
                prefix: v.key.prefix.clone(),
                username: v.username.clone(),
                status: if v.status == "active" {
                    status_of(used, false)
                } else {
                    v.status
                },
                used_pct: used,
                reset_at_ms: top.map(|t| t.reset_at_ms),
                lines,
            }
        })
        .collect())
}

async fn key_infos(st: &Arc<AppState>, force: bool) -> HashMap<String, KeyInfo> {
    if !st.config.read().quota.probe_key_info {
        return HashMap::new();
    }
    let mut out: HashMap<String, KeyInfo> = HashMap::new();
    let accounts: Vec<Account> = st
        .accounts()
        .into_iter()
        .filter(|a| a.enabled && has_key_info(&a.provider))
        .collect();
    let futs = accounts.iter().map(|a| probe(st, a, force));
    for (a, info) in accounts.iter().zip(futures::future::join_all(futs).await) {
        if let Some(i) = info {
            out.insert(a.id.clone(), i);
        }
    }
    out
}

// --------------------------------------------------------------- handlers

/// `GET /api/quota` (owner): every account and hub key.
pub async fn get(State(st): St) -> Response {
    doc(&st, false).await
}

/// `POST /api/quota/refresh` (owner): recount manual limits and re-run the opt-in
/// key-info probes now.
pub async fn refresh(State(st): St) -> Response {
    doc(&st, true).await
}

async fn doc(st: &Arc<AppState>, force: bool) -> Response {
    let s2 = st.clone();
    let _ = tokio::task::spawn_blocking(move || s2.quota.refresh_all(&s2)).await;
    let infos = key_infos(st, force).await;
    let keys = match st.store.list_keys(None).and_then(|k| key_quota(st, k)) {
        Ok(k) => k,
        Err(e) => return store_err(e),
    };
    Json(QuotaDoc {
        warn_at_pct: WARN_AT_PCT,
        config: Some(st.config.read().quota.clone()),
        accounts: account_views(st, &infos),
        keys,
    })
    .into_response()
}

/// `PUT /api/quota/config` (owner): replace `[quota]`.
pub async fn put_config(State(st): St, Json(mut q): Json<QuotaConfig>) -> Response {
    q.accounts.retain(|_, l| l.any());
    q.providers.retain(|_, l| l.any());
    for l in q.accounts.values_mut().chain(q.providers.values_mut()) {
        l.timezone = l
            .timezone
            .take()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
    }
    if let Err(e) = q.validate() {
        return api_error(StatusCode::BAD_REQUEST, e);
    }
    let registry = st.registry();
    if let Some(p) = q.providers.keys().find(|p| registry.get(p).is_none()) {
        return api_error(StatusCode::BAD_REQUEST, format!("unknown provider '{p}'"));
    }
    if let Some(a) = q.accounts.keys().find(|a| st.account(a).is_none()) {
        return api_error(StatusCode::BAD_REQUEST, format!("unknown account '{a}'"));
    }
    let mut cfg = st.config.read().clone();
    cfg.quota = q;
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    doc(&st, false).await
}

/// `GET /api/me/quota` (any signed-in account): quota of the caller's own hub keys
/// (every key for the owner). No provider accounts.
pub async fn my_quota(State(st): St, Extension(p): Extension<Principal>) -> Response {
    let Some(s) = p.session() else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "sign in with an account to use /api/me (the admin token has no account)",
        );
    };
    let filter = (s.user.role != UserRole::Owner).then_some(s.user.id.as_str());
    match st.store.list_keys(filter).and_then(|k| key_quota(&st, k)) {
        Ok(keys) => Json(QuotaDoc {
            warn_at_pct: WARN_AT_PCT,
            config: None,
            accounts: Vec::new(),
            keys,
        })
        .into_response(),
        Err(e) => store_err(e),
    }
}

/// `GET /view/api/quota` (viewer): accounts without ids, labels, manual limits or
/// key info; no hub keys.
pub async fn view(State(st): St) -> Response {
    let accounts = account_views(&st, &HashMap::new())
        .into_iter()
        .map(|mut a| {
            a.account_id = None;
            a.label = None;
            a.key_info = None;
            a.suggested = None;
            a.manual = a.manual.map(|m| ManualView {
                limits: ManualLimits::default(),
                inherited: m.inherited,
                lines: m.lines,
            });
            a
        })
        .collect();
    Json(QuotaDoc {
        warn_at_pct: WARN_AT_PCT,
        config: None,
        accounts,
        keys: Vec::new(),
    })
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_quota_from_lines() {
        let lines = vec![
            line("daily requests", "requests", 50.0, 100.0, 10_000),
            line("monthly budget", "usd", 9.0, 10.0, 90_000),
        ];
        let q = manual_quota(&lines, 1_000).unwrap();
        assert!(!q.exhausted);
        assert!((q.used_fraction - 0.9).abs() < 1e-9);
        assert_eq!(q.resets_in, Duration::from_millis(89_000));
        assert_eq!(q.detail, "monthly budget $9.00/$10.00");

        let lines = vec![
            line("daily requests", "requests", 100.0, 100.0, 10_000),
            line("monthly tokens", "tokens", 10.0, 100.0, 90_000),
        ];
        let q = manual_quota(&lines, 1_000).unwrap();
        assert!(q.exhausted);
        assert_eq!(q.resets_in, Duration::from_millis(9_000));
        assert_eq!(q.detail, "daily requests 100/100");
        assert!(manual_quota(&[], 0).is_none());
        // A zero limit blocks.
        let q = manual_quota(&[line("daily requests", "requests", 0.0, 0.0, 5)], 0).unwrap();
        assert!(q.exhausted);
    }

    #[test]
    fn status_thresholds() {
        assert_eq!(status_of(None, false), "unknown");
        assert_eq!(status_of(Some(79.9), false), "ok");
        assert_eq!(status_of(Some(80.0), false), "warning");
        assert_eq!(status_of(Some(100.0), false), "exhausted");
        assert_eq!(status_of(Some(10.0), true), "exhausted");
    }

    #[test]
    fn key_info_parsing() {
        let or = serde_json::json!({"data": {
            "label": "sk-or-v1-abc...", "limit": 20, "limit_remaining": 5.5,
            "limit_reset": "monthly", "usage": 14.5, "usage_daily": 1.25,
            "usage_monthly": 14.5, "is_free_tier": false,
            "free_model_daily_requests": {"limit": 1000, "remaining": 990, "used": 10}
        }});
        let k = parse_key_info("openrouter", &or, 7);
        assert_eq!(k.credit_limit_usd, Some(20.0));
        assert_eq!(k.credit_remaining_usd, Some(5.5));
        assert_eq!(k.credit_reset.as_deref(), Some("monthly"));
        assert_eq!(k.free_requests_remaining, Some(990));
        let ds = serde_json::json!({"is_available": true, "balance_infos": [
            {"currency": "CNY", "total_balance": "110.00", "granted_balance": "10.00",
             "topped_up_balance": "100.00"}]});
        let k = parse_key_info("deepseek", &ds, 7);
        assert_eq!(k.available, Some(true));
        assert_eq!(
            k.balances,
            vec![Balance {
                currency: "CNY".into(),
                total: 110.0
            }]
        );
        // The parsed info never carries the key's label or any secret.
        let s = serde_json::to_string(&parse_key_info("openrouter", &or, 7)).unwrap();
        assert!(!s.contains("sk-or"));
    }
}
