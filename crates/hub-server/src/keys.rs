//! Hub-issued `/v1` keys (`sk-hub-u-…`, ADR-008): authentication, limit
//! enforcement with reservations, and the owner's `/api/keys` endpoints.
//!
//! Limits are checked against in-memory per-key counters (O(1) per request),
//! seeded from the `key_usage_hourly` rollup the first time a key is used in
//! this process. Every request reserves an estimate before dispatch and
//! settles it with the real usage when it finishes, so concurrent requests
//! cannot overshoot a token limit by more than their estimation error.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use hub_store::{ApiKey, KeyLimits, KeyUsage, UserRole};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::admin::store_err;
use crate::auth::{Principal, SessionInfo};
use crate::crypto::sha256_hex;
use crate::state::AppState;
use crate::util::{api_error, now_ms};

type St = State<Arc<AppState>>;

/// Output tokens assumed when a request sets no `max_tokens`.
pub const DEFAULT_OUTPUT_ESTIMATE: u64 = 1024;
/// Cap on the output part of the reservation.
pub const MAX_OUTPUT_ESTIMATE: u64 = 32_768;

/// Generate a new key: `(token, sha256 hex, display prefix)`.
pub fn generate() -> (String, String, String) {
    let token = format!(
        "{}{}",
        hub_store::HUB_KEY_PREFIX,
        hub_store::random_token(40)
    );
    let hash = sha256_hex(&token);
    let prefix = token
        .chars()
        .take(hub_store::HUB_KEY_PREFIX.len() + 4)
        .collect();
    (token, hash, prefix)
}

/// `*`/`?` glob, case-insensitive.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Whether `limits` allow `model` (empty list = any).
pub fn model_allowed(limits: &KeyLimits, model: &str) -> bool {
    limits.models.is_empty() || limits.models.iter().any(|g| glob_match(g.trim(), model))
}

type AuthErr = (StatusCode, String);

fn check_usable(st: &AppState, key: &ApiKey) -> Result<(), AuthErr> {
    if let Some(t) = key.revoked_at_ms {
        return Err((
            StatusCode::FORBIDDEN,
            format!(
                "this 9AIHub key ('{}') was revoked at {}",
                key.name,
                fmt_ts(t)
            ),
        ));
    }
    if let Some(exp) = key.expires_at_ms {
        if exp <= now_ms() {
            return Err((
                StatusCode::FORBIDDEN,
                format!(
                    "this 9AIHub key ('{}') expired at {}",
                    key.name,
                    fmt_ts(exp)
                ),
            ));
        }
    }
    if let Some(uid) = &key.user_id {
        match st.store.get_user(uid) {
            Ok(u) if !u.disabled => {}
            _ => {
                return Err((
                    StatusCode::FORBIDDEN,
                    "the account that owns this 9AIHub key is disabled".into(),
                ))
            }
        }
    }
    Ok(())
}

/// Look up a presented `sk-hub-u-…` token (SQLite, unique hash index, so a
/// revocation from the UI or CLI applies to the very next request).
pub fn authenticate(st: &AppState, token: &str) -> Result<Arc<ApiKey>, AuthErr> {
    let key = st
        .store
        .key_by_hash(&sha256_hex(token))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                "invalid 9AIHub API key".to_string(),
            )
        })?;
    check_usable(st, &key)?;
    Ok(Arc::new(key))
}

/// A signed-in browser using one of its keys by id (the owner may use any).
pub fn authenticate_session_key(
    st: &AppState,
    s: &SessionInfo,
    key_id: &str,
) -> Result<Arc<ApiKey>, AuthErr> {
    let key = st.store.get_key(key_id).map_err(|_| {
        (
            StatusCode::FORBIDDEN,
            "no such key for this account".to_string(),
        )
    })?;
    if s.user.role != UserRole::Owner && key.user_id.as_deref() != Some(s.user.id.as_str()) {
        return Err((StatusCode::FORBIDDEN, "no such key for this account".into()));
    }
    check_usable(st, &key)?;
    Ok(Arc::new(key))
}

fn fmt_ts(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M %Z")
                .to_string()
        })
        .unwrap_or_else(|_| ms.to_string())
}

fn fmt_n(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn fmt_in(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

// ------------------------------------------------------------- calendar

/// Local day key, month key, and unix ms of the next local midnight / month start.
#[derive(Debug, Clone, PartialEq)]
pub struct Calendar {
    pub day: String,
    pub month_start_day: String,
    pub next_day_ms: i64,
    pub next_month_ms: i64,
}

impl Calendar {
    pub fn now() -> Self {
        Self::at(jiff::Zoned::now())
    }

    pub fn at(now: jiff::Zoned) -> Self {
        let date = now.date();
        let tz = now.time_zone().clone();
        let at_midnight = |d: jiff::civil::Date| {
            d.to_zoned(tz.clone())
                .map(|z| z.timestamp().as_millisecond())
                .unwrap_or(i64::MAX)
        };
        let next_day = date.tomorrow().map(at_midnight).unwrap_or(i64::MAX);
        let first = date.first_of_month();
        let next_month = first
            .checked_add(jiff::ToSpan::months(1))
            .map(at_midnight)
            .unwrap_or(i64::MAX);
        Self {
            day: date.to_string(),
            month_start_day: first.to_string(),
            next_day_ms: next_day,
            next_month_ms: next_month,
        }
    }
}

// --------------------------------------------------------------- limiter

#[derive(Debug, Default, Clone, Copy)]
struct Window {
    tokens: u64,
    usd: f64,
}

#[derive(Debug)]
struct Counter {
    day: String,
    month: String,
    today: Window,
    month_used: Window,
    reserved_tokens: u64,
    in_flight: u32,
    recent: VecDeque<Instant>,
    last_touch: Option<Instant>,
}

/// Why a request was refused.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitError {
    pub status: u16,
    pub message: String,
    /// Seconds until the limit resets (`Retry-After`).
    pub retry_after_s: Option<u64>,
}

/// A reservation to settle when the request ends.
#[derive(Debug, Clone)]
pub struct Reservation {
    pub key_id: String,
    pub tokens: u64,
}

/// Live counters of a key (for the dashboard).
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct LiveCounters {
    pub reserved_tokens: u64,
    pub in_flight: u32,
    pub requests_last_minute: u32,
}

#[derive(Default)]
pub struct KeyLimiter {
    counters: Mutex<HashMap<String, Counter>>,
}

impl KeyLimiter {
    fn seed(st: &AppState, key_id: &str, cal: &Calendar) -> Counter {
        let mut c = Counter {
            day: cal.day.clone(),
            month: cal.month_start_day.clone(),
            today: Window::default(),
            month_used: Window::default(),
            reserved_tokens: 0,
            in_flight: 0,
            recent: VecDeque::new(),
            last_touch: None,
        };
        match st
            .store
            .key_daily_series(&[key_id.to_string()], &cal.month_start_day)
        {
            Ok(rows) => {
                for (day, u) in rows {
                    let w = Window {
                        tokens: u.tokens(),
                        usd: u.cost_usd,
                    };
                    c.month_used.tokens += w.tokens;
                    c.month_used.usd += w.usd;
                    if day == cal.day {
                        c.today = w;
                    }
                }
            }
            Err(e) => tracing::warn!(error = %e, key = key_id, "cannot seed key usage"),
        }
        c
    }

    fn roll(c: &mut Counter, cal: &Calendar) {
        if c.month != cal.month_start_day {
            c.month = cal.month_start_day.clone();
            c.month_used = Window::default();
        }
        if c.day != cal.day {
            c.day = cal.day.clone();
            c.today = Window::default();
        }
    }

    /// Check every limit of `key` for a request to `model` estimated at
    /// `estimate` tokens; on success reserve the estimate.
    pub fn check_and_reserve(
        &self,
        st: &AppState,
        key: &ApiKey,
        model: &str,
        estimate: u64,
        now: Instant,
        cal: &Calendar,
    ) -> Result<Reservation, LimitError> {
        let l = &key.limits;
        let now_wall = now_ms();
        if !model_allowed(l, model) {
            return Err(LimitError {
                status: 403,
                message: format!(
                    "model '{model}' is not allowed for 9AIHub key '{}' (allowed: {})",
                    key.name,
                    l.models.join(", ")
                ),
                retry_after_s: None,
            });
        }
        let mut map = self.counters.lock();
        if !map.contains_key(&key.id) {
            let c = Self::seed(st, &key.id, cal);
            map.insert(key.id.clone(), c);
        }
        let c = map.get_mut(&key.id).expect("inserted");
        Self::roll(c, cal);
        let secs_until = |ms: i64| u64::try_from((ms - now_wall).max(1000) / 1000).unwrap_or(1);
        let reset_day = secs_until(cal.next_day_ms);
        let reset_month = secs_until(cal.next_month_ms);
        let err = |what: &str, limit: String, used: String, secs: u64, at_ms: i64| LimitError {
            status: 429,
            message: format!(
                "{what} of {limit} reached for 9AIHub key '{}' (used {used}); resets at {} (in {})",
                key.name,
                fmt_ts(at_ms),
                fmt_in(secs)
            ),
            retry_after_s: Some(secs),
        };

        if let Some(rpm) = l.rpm {
            while c
                .recent
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(60))
            {
                c.recent.pop_front();
            }
            if c.recent.len() as u64 >= u64::from(rpm) {
                let oldest = c.recent.front().copied().unwrap_or(now);
                let wait =
                    Duration::from_secs(60).saturating_sub(now.saturating_duration_since(oldest));
                let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
                let secs = secs.max(1);
                return Err(LimitError {
                    status: 429,
                    message: format!(
                        "rate limit of {rpm} requests per minute reached for 9AIHub key '{}'; resets in {secs}s",
                        key.name
                    ),
                    retry_after_s: Some(secs),
                });
            }
        }
        let pending = c.reserved_tokens + estimate;
        if let Some(lim) = l.daily_tokens {
            if c.today.tokens >= lim || c.today.tokens + pending > lim {
                return Err(err(
                    "daily token limit",
                    format!("{} tokens", fmt_n(lim)),
                    format!(
                        "{}{}",
                        fmt_n(c.today.tokens),
                        if c.reserved_tokens > 0 {
                            format!(" + {} in flight", fmt_n(c.reserved_tokens))
                        } else {
                            String::new()
                        }
                    ),
                    reset_day,
                    cal.next_day_ms,
                ));
            }
        }
        if let Some(lim) = l.monthly_tokens {
            if c.month_used.tokens >= lim || c.month_used.tokens + pending > lim {
                return Err(err(
                    "monthly token limit",
                    format!("{} tokens", fmt_n(lim)),
                    fmt_n(c.month_used.tokens),
                    reset_month,
                    cal.next_month_ms,
                ));
            }
        }
        if let Some(cap) = l.daily_usd {
            if c.today.usd >= cap {
                return Err(err(
                    "daily cost cap",
                    format!("${cap:.2}"),
                    format!("${:.4}", c.today.usd),
                    reset_day,
                    cal.next_day_ms,
                ));
            }
        }
        if let Some(cap) = l.monthly_usd {
            if c.month_used.usd >= cap {
                return Err(err(
                    "monthly cost cap",
                    format!("${cap:.2}"),
                    format!("${:.4}", c.month_used.usd),
                    reset_month,
                    cal.next_month_ms,
                ));
            }
        }
        if l.rpm.is_some() {
            c.recent.push_back(now);
        }
        c.reserved_tokens += estimate;
        c.in_flight += 1;
        let touch = c
            .last_touch
            .is_none_or(|t| now.saturating_duration_since(t) > Duration::from_secs(60));
        if touch {
            c.last_touch = Some(now);
        }
        drop(map);
        if touch {
            let _ = st.store.touch_key(&key.id, now_wall);
        }
        Ok(Reservation {
            key_id: key.id.clone(),
            tokens: estimate,
        })
    }

    /// Release a reservation and add the real usage.
    pub fn settle(&self, r: &Reservation, tokens: u64, usd: f64, cal: &Calendar) {
        let mut map = self.counters.lock();
        if let Some(c) = map.get_mut(&r.key_id) {
            Self::roll(c, cal);
            c.reserved_tokens = c.reserved_tokens.saturating_sub(r.tokens);
            c.in_flight = c.in_flight.saturating_sub(1);
            c.today.tokens += tokens;
            c.today.usd += usd;
            c.month_used.tokens += tokens;
            c.month_used.usd += usd;
        }
    }

    pub fn live(&self, key_id: &str, now: Instant) -> LiveCounters {
        let map = self.counters.lock();
        map.get(key_id)
            .map(|c| LiveCounters {
                reserved_tokens: c.reserved_tokens,
                in_flight: c.in_flight,
                requests_last_minute: c
                    .recent
                    .iter()
                    .filter(|t| now.saturating_duration_since(**t) < Duration::from_secs(60))
                    .count() as u32,
            })
            .unwrap_or_default()
    }

    /// Forget a key's counters (after delete).
    pub fn forget(&self, key_id: &str) {
        self.counters.lock().remove(key_id);
    }
}

/// Reservation estimate for a decoded request.
pub fn estimate(req: &hub_ir::ChatRequest) -> u64 {
    let out = req
        .max_tokens
        .map(u64::from)
        .unwrap_or(DEFAULT_OUTPUT_ESTIMATE)
        .min(MAX_OUTPUT_ESTIMATE);
    req.approx_input_tokens() + out
}

// ------------------------------------------------------------- views/API

#[derive(Serialize)]
pub struct KeyView {
    #[serde(flatten)]
    pub key: ApiKey,
    /// Owner's username (`None` = standalone key).
    pub username: Option<String>,
    /// `active`, `revoked` or `expired`.
    pub status: &'static str,
    pub usage: UsageWindows,
    pub live: LiveCounters,
    pub resets: Resets,
}

#[derive(Serialize, Default)]
pub struct UsageWindows {
    pub today: KeyUsage,
    pub month: KeyUsage,
}

#[derive(Serialize)]
pub struct Resets {
    pub day_ms: i64,
    pub month_ms: i64,
}

pub(crate) fn key_views(st: &AppState, keys: Vec<ApiKey>) -> hub_store::Result<Vec<KeyView>> {
    let cal = Calendar::now();
    let today = st.store.key_usage_since_day(&cal.day)?;
    let month = st.store.key_usage_since_day(&cal.month_start_day)?;
    let users: HashMap<String, String> = st
        .store
        .list_users()?
        .into_iter()
        .map(|u| (u.id, u.username))
        .collect();
    let now = now_ms();
    let inst = Instant::now();
    Ok(keys
        .into_iter()
        .map(|k| {
            let status = if k.revoked_at_ms.is_some() {
                "revoked"
            } else if k.expires_at_ms.is_some_and(|e| e <= now) {
                "expired"
            } else {
                "active"
            };
            KeyView {
                username: k.user_id.as_ref().and_then(|u| users.get(u).cloned()),
                status,
                usage: UsageWindows {
                    today: today.get(&k.id).copied().unwrap_or_default(),
                    month: month.get(&k.id).copied().unwrap_or_default(),
                },
                live: st.key_limiter.live(&k.id, inst),
                resets: Resets {
                    day_ms: cal.next_day_ms,
                    month_ms: cal.next_month_ms,
                },
                key: k,
            }
        })
        .collect())
}

#[derive(Deserialize, Default)]
pub struct KeyListQuery {
    user_id: Option<String>,
}

/// `GET /api/keys[?user_id=]`
pub async fn list(State(st): St, Query(q): Query<KeyListQuery>) -> Response {
    match st
        .store
        .list_keys(q.user_id.as_deref())
        .and_then(|k| key_views(&st, k))
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => store_err(e),
    }
}

/// Body of `POST /api/keys` and `PATCH /api/keys/{id}`.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct KeyBody {
    pub name: Option<String>,
    /// Owning user id or username (create only).
    pub user: Option<String>,
    #[serde(flatten)]
    pub limits: Option<KeyLimitsPatch>,
    /// Absolute expiry (unix ms); `null` clears it on PATCH.
    #[serde(default, deserialize_with = "double_option")]
    pub expires_at_ms: Option<Option<i64>>,
    /// Convenience: expire in N days.
    pub expires_in_days: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct KeyLimitsPatch {
    pub daily_tokens: Option<u64>,
    pub monthly_tokens: Option<u64>,
    pub daily_usd: Option<f64>,
    pub monthly_usd: Option<f64>,
    pub rpm: Option<u32>,
    pub models: Option<Vec<String>>,
    /// Runaway Guard per-session caps (ADR-015); 0 clears.
    pub session_tokens: Option<u64>,
    pub session_usd: Option<f64>,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}

fn validate_limits(l: &KeyLimits) -> Result<(), String> {
    for (n, v) in [
        ("daily_usd", l.daily_usd),
        ("monthly_usd", l.monthly_usd),
        ("session_usd", l.session_usd),
    ] {
        if let Some(v) = v {
            if !v.is_finite() || v < 0.0 {
                return Err(format!("{n} must be a non-negative number"));
            }
        }
    }
    if l.models.len() > 64
        || l.models
            .iter()
            .any(|m| m.trim().is_empty() || m.len() > 200)
    {
        return Err("models must be up to 64 non-empty globs".into());
    }
    Ok(())
}

fn clean_name(n: &str) -> Result<String, String> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > 80 {
        return Err("name must be 1-80 characters".into());
    }
    Ok(n.to_string())
}

/// `POST /api/keys`: create a key; the token is in the response once.
pub async fn create(State(st): St, Json(b): Json<KeyBody>) -> Response {
    let name = match clean_name(b.name.as_deref().unwrap_or("")) {
        Ok(n) => n,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };
    let user_id = match b.user.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        None => None,
        Some(u) => match st.store.find_user(u) {
            Ok(u) => Some(u.id),
            Err(e) => return store_err(e),
        },
    };
    let p = b.limits.unwrap_or_default();
    let limits = KeyLimits {
        daily_tokens: p.daily_tokens.filter(|v| *v > 0),
        monthly_tokens: p.monthly_tokens.filter(|v| *v > 0),
        daily_usd: p.daily_usd,
        monthly_usd: p.monthly_usd,
        rpm: p.rpm.filter(|v| *v > 0),
        models: p
            .models
            .unwrap_or_default()
            .into_iter()
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .collect(),
        session_tokens: p.session_tokens.filter(|v| *v > 0),
        session_usd: p.session_usd.filter(|v| *v > 0.0),
    };
    if let Err(e) = validate_limits(&limits) {
        return api_error(StatusCode::BAD_REQUEST, e);
    }
    let now = now_ms();
    let expires = match (b.expires_in_days, b.expires_at_ms.flatten()) {
        (Some(d), _) if d > 0 => Some(now + i64::from(d) * 86_400_000),
        (_, Some(t)) if t <= now => {
            return api_error(StatusCode::BAD_REQUEST, "expires_at_ms is in the past")
        }
        (_, t) => t,
    };
    let (token, hash, prefix) = generate();
    let key = ApiKey {
        id: format!("key_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
        name,
        user_id,
        prefix,
        limits,
        expires_at_ms: expires,
        revoked_at_ms: None,
        created_at_ms: now,
        last_used_ms: None,
    };
    if let Err(e) = st.store.insert_key(&key, &hash) {
        return store_err(e);
    }
    let view = match key_views(&st, vec![key]) {
        Ok(mut v) => v.remove(0),
        Err(e) => return store_err(e),
    };
    (
        StatusCode::CREATED,
        Json(json!({ "key": view, "token": token })),
    )
        .into_response()
}

/// `PATCH /api/keys/{id}`: rename, change limits or expiry.
pub async fn update(State(st): St, Path(id): Path<String>, Json(b): Json<KeyBody>) -> Response {
    let mut key = match st.store.get_key(&id) {
        Ok(k) => k,
        Err(e) => return store_err(e),
    };
    if let Some(n) = &b.name {
        match clean_name(n) {
            Ok(n) => key.name = n,
            Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
        }
    }
    if let Some(p) = b.limits {
        // In a PATCH a present field replaces the limit; 0 clears it.
        if let Some(v) = p.daily_tokens {
            key.limits.daily_tokens = (v > 0).then_some(v);
        }
        if let Some(v) = p.monthly_tokens {
            key.limits.monthly_tokens = (v > 0).then_some(v);
        }
        if let Some(v) = p.daily_usd {
            key.limits.daily_usd = (v > 0.0).then_some(v);
        }
        if let Some(v) = p.monthly_usd {
            key.limits.monthly_usd = (v > 0.0).then_some(v);
        }
        if let Some(v) = p.session_tokens {
            key.limits.session_tokens = (v > 0).then_some(v);
        }
        if let Some(v) = p.session_usd {
            key.limits.session_usd = (v > 0.0).then_some(v);
        }
        if let Some(v) = p.rpm {
            key.limits.rpm = (v > 0).then_some(v);
        }
        if let Some(m) = p.models {
            key.limits.models = m
                .into_iter()
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .collect();
        }
    }
    if let Err(e) = validate_limits(&key.limits) {
        return api_error(StatusCode::BAD_REQUEST, e);
    }
    if let Some(d) = b.expires_in_days {
        key.expires_at_ms = (d > 0).then(|| now_ms() + i64::from(d) * 86_400_000);
    } else if let Some(t) = b.expires_at_ms {
        key.expires_at_ms = t;
    }
    if let Err(e) = st
        .store
        .update_key(&key.id, &key.name, &key.limits, key.expires_at_ms)
    {
        return store_err(e);
    }
    match key_views(&st, vec![key]) {
        Ok(mut v) => Json(v.remove(0)).into_response(),
        Err(e) => store_err(e),
    }
}

/// `DELETE /api/keys/{id}`: revoke (effective on the next request).
pub async fn revoke(State(st): St, Path(id): Path<String>) -> Response {
    if let Err(e) = st.store.revoke_key(&id, now_ms()) {
        return store_err(e);
    }
    match st.store.get_key(&id).and_then(|k| key_views(&st, vec![k])) {
        Ok(mut v) => Json(v.remove(0)).into_response(),
        Err(e) => store_err(e),
    }
}

// --------------------------------------------------------------- /api/me

fn session_user(p: &Principal) -> Result<&Arc<SessionInfo>, Response> {
    p.session().ok_or_else(|| {
        api_error(
            StatusCode::BAD_REQUEST,
            "sign in with an account to use /api/me (the admin token has no account)",
        )
    })
}

/// `GET /api/me/keys`: the signed-in user's keys (all keys for the owner).
pub async fn my_keys(State(st): St, Extension(p): Extension<Principal>) -> Response {
    let s = match session_user(&p) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let filter = (s.user.role != UserRole::Owner).then_some(s.user.id.as_str());
    match st.store.list_keys(filter).and_then(|k| key_views(&st, k)) {
        Ok(v) => Json(v).into_response(),
        Err(e) => store_err(e),
    }
}

#[derive(Deserialize, Default)]
pub struct DaysQuery {
    days: Option<u32>,
}

/// `GET /api/me/usage?days=30`: totals, daily series and recent requests of
/// the user's own keys (request rows are redacted like the viewer's).
pub async fn my_usage(
    State(st): St,
    Extension(p): Extension<Principal>,
    Query(q): Query<DaysQuery>,
) -> Response {
    let s = match session_user(&p) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let days = q.days.unwrap_or(30).clamp(1, 366);
    let from = hub_store::analytics::window_start(days).to_string();
    let ids: Vec<String> = match st.store.list_keys(Some(&s.user.id)) {
        Ok(k) => k.into_iter().map(|k| k.id).collect(),
        Err(e) => return store_err(e),
    };
    let series = match st.store.key_daily_series(&ids, &from) {
        Ok(s) => s,
        Err(e) => return store_err(e),
    };
    let mut total = KeyUsage::default();
    for (_, u) in &series {
        total.requests += u.requests;
        total.errors += u.errors;
        total.input_tokens += u.input_tokens;
        total.output_tokens += u.output_tokens;
        total.cost_usd += u.cost_usd;
    }
    let recent = match st.store.recent_requests_for_keys(&ids, 50) {
        Ok(r) => r
            .into_iter()
            .map(crate::viewer::redact_log)
            .collect::<Vec<_>>(),
        Err(e) => return store_err(e),
    };
    Json(json!({
        "days": days,
        "total": total,
        "series": series.into_iter().map(|(day, u)| json!({"day": day, "usage": u})).collect::<Vec<_>>(),
        "recent": recent,
    }))
    .into_response()
}

/// `GET /api/me/models`: models the user's active keys may use.
pub async fn my_models(State(st): St, Extension(p): Extension<Principal>) -> Response {
    let s = match session_user(&p) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if s.user.role == UserRole::Owner {
        return crate::admin::model_list(&st, |_| true);
    }
    let now = now_ms();
    let keys: Vec<ApiKey> = match st.store.list_keys(Some(&s.user.id)) {
        Ok(k) => k
            .into_iter()
            .filter(|k| k.revoked_at_ms.is_none() && k.expires_at_ms.is_none_or(|e| e > now))
            .collect(),
        Err(e) => return store_err(e),
    };
    crate::admin::model_list(&st, |id| keys.iter().any(|k| model_allowed(&k.limits, id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("hub/*", "hub/balanced"));
        assert!(glob_match("HUB/*", "hub/x"));
        assert!(!glob_match("hub/*", "anthropic/claude"));
        assert!(glob_match(
            "anthropic/claude-*-4*",
            "anthropic/claude-sonnet-4-5"
        ));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("gpt-?", "gpt-5"));
        assert!(!glob_match("gpt-?", "gpt-55"));
        assert!(glob_match("exact/model", "exact/model"));
        assert!(!glob_match("exact/model", "exact/model2"));
    }

    #[test]
    fn generated_keys() {
        let (t, h, p) = generate();
        assert!(t.starts_with("sk-hub-u-") && t.len() == 9 + 40);
        assert_eq!(h, sha256_hex(&t));
        assert!(t.starts_with(&p) && p.len() == 13);
        assert_ne!(generate().0, t);
    }

    #[test]
    fn calendar_resets() {
        let z: jiff::Zoned = "2026-12-31T23:30:00+00:00[UTC]".parse().unwrap();
        let c = Calendar::at(z);
        assert_eq!(c.day, "2026-12-31");
        assert_eq!(c.month_start_day, "2026-12-01");
        let next: jiff::Timestamp = "2027-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(c.next_day_ms, next.as_millisecond());
        assert_eq!(c.next_month_ms, next.as_millisecond());
    }
}
