//! Read-only Viewer API (`/view/api/*`, ADR-007) and the admin `/api/share`
//! endpoints that turn it on and off.
//!
//! The viewer token (`sk-hub-view-…`) is a third, low-privilege credential:
//! it can read usage metadata (stats, breakdowns, topology, a redacted request
//! log, provider health and the live flow) and nothing else. It is accepted
//! through reverse proxies and tunnels, rate-limited, compared in constant
//! time, and absent (sharing off) until `9aihub share` or the desktop toggle
//! creates it. Viewer responses never contain the proxy key, the admin token,
//! provider keys, base URLs, upstream error text or prompt/response content.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_router::AccountHealth;
use hub_store::{Config, RequestLog};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::admin::{store_err, LimitQuery};
use crate::state::AppState;
use crate::usage::{RangeQuery, WindowQuery};
use crate::util::api_error;

type St = State<Arc<AppState>>;

/// Extra `Host` names (comma-separated) accepted for `/view/*` and the static
/// web UI only, e.g. a Cloudflare Tunnel or Tailscale hostname. Adds to
/// `view_hosts` in the config file.
pub const VIEW_HOSTS_ENV: &str = "NINEAIHUB_VIEW_HOSTS";

/// Error text shown in place of upstream error details.
pub const HIDDEN_ERROR: &str = "request failed (details are hidden in view-only mode)";

// ------------------------------------------------------------- host allowlist

/// Whether `host` (a `Host` header value) is one of the configured viewer hosts.
#[cfg(test)]
pub fn view_host_allowed(host: &str, configured: &[String]) -> bool {
    let name = hub_store::normalize_host(host);
    if name.is_empty() {
        return false;
    }
    let env = std::env::var(VIEW_HOSTS_ENV).unwrap_or_default();
    configured
        .iter()
        .map(String::as_str)
        .chain(env.split(','))
        .any(|h| {
            let h = hub_store::normalize_host(h);
            !h.is_empty() && h == name
        })
}

// ---------------------------------------------------------------- rate limit

/// Burst size of a viewer token bucket.
pub const RATE_BURST: f64 = 120.0;
/// Refill rate (requests per second) of a viewer token bucket.
pub const RATE_PER_SEC: f64 = 2.0;

struct Bucket {
    tokens: f64,
    at: Instant,
}

/// A tiny in-process token bucket per key (the viewer token, or a shared key
/// for failed attempts so that guessing tokens is throttled too).
pub struct RateLimiter {
    burst: f64,
    per_sec: f64,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(RATE_BURST, RATE_PER_SEC)
    }
}

impl RateLimiter {
    pub fn new(burst: f64, per_sec: f64) -> Self {
        Self {
            burst,
            per_sec,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Take one token for `key`. `Err(seconds)` = retry after.
    pub fn check(&self, key: &str, now: Instant) -> Result<(), u64> {
        let mut map = self.buckets.lock();
        if map.len() > 64 {
            // Only a handful of keys ever exist; drop idle full buckets.
            let (burst, per_sec) = (self.burst, self.per_sec);
            map.retain(|_, b| b.tokens + now.duration_since(b.at).as_secs_f64() * per_sec < burst);
        }
        let b = map.entry(key.to_string()).or_insert(Bucket {
            tokens: self.burst,
            at: now,
        });
        let elapsed = now.saturating_duration_since(b.at).as_secs_f64();
        b.tokens = (b.tokens + elapsed * self.per_sec).min(self.burst);
        b.at = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(())
        } else {
            let wait = ((1.0 - b.tokens) / self.per_sec).ceil().max(1.0);
            Err(wait as u64)
        }
    }
}

// ----------------------------------------------------------------- redaction

/// A request log row as the viewer sees it: metadata only. The account id,
/// upstream error text and failure details in the route reason are removed.
pub fn redact_log(mut log: RequestLog) -> RequestLog {
    log.account_id = None;
    let failed = log.error.is_some();
    if failed {
        log.error = Some(HIDDEN_ERROR.to_string());
    }
    // `route_reason` is the router's own explanation, but failure summaries
    // (" (after: …)") and error messages can echo upstream text.
    log.route_reason = if failed {
        String::new()
    } else {
        let head = log
            .route_reason
            .split(" (after: ")
            .next()
            .unwrap_or_default();
        crate::util::redact(head)
    };
    log
}

/// Drop upstream error text from health rows.
pub fn redact_health(rows: &mut [AccountHealth]) {
    for h in rows {
        h.last_error = None;
    }
}

// ------------------------------------------------------------------ handlers

#[derive(Serialize)]
struct ViewStatus {
    version: &'static str,
    /// Always `"viewer"`: the UI hides every write control.
    role: &'static str,
    uptime_s: u64,
    default_profile: String,
    squeeze_enabled: bool,
}

/// `GET /view/api/status`: no host, port, keys or secrets backend.
pub async fn status(State(st): St) -> Response {
    let cfg = st.config.read();
    Json(ViewStatus {
        version: env!("CARGO_PKG_VERSION"),
        role: "viewer",
        uptime_s: st.started_at.elapsed().as_secs(),
        default_profile: cfg.router.default_profile.clone(),
        squeeze_enabled: cfg.squeeze.enabled,
    })
    .into_response()
}

/// `GET /view/api/stats?range=…` (same payload as `/api/stats`).
pub async fn stats(st: St, q: Query<RangeQuery>) -> Response {
    crate::usage::stats(st, q).await
}

/// `GET /view/api/usage/breakdown?range=…&by=…`
pub async fn breakdown(st: St, q: Query<RangeQuery>) -> Response {
    crate::usage::breakdown(st, q).await
}

/// `GET /view/api/topology?window=…`
pub async fn topology(st: St, q: Query<WindowQuery>) -> Response {
    crate::usage::topology_view(st, q).await
}

/// `GET /view/api/requests?limit=…`: redacted rows ([`redact_log`]).
pub async fn requests(State(st): St, Query(q): Query<LimitQuery>) -> Response {
    let limit = q.limit();
    let store = st.store.clone();
    match tokio::task::spawn_blocking(move || store.recent_requests(limit)).await {
        Ok(Ok(rows)) => Json(rows.into_iter().map(redact_log).collect::<Vec<_>>()).into_response(),
        Ok(Err(e)) => store_err(e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `GET /view/api/providers`: providers with accounts, health only.
pub async fn providers(State(st): St) -> Response {
    crate::admin::provider_list(&st, true)
}

/// `GET /view/api/events`: `request` (redacted), `flow` and `health` events.
pub async fn events(State(st): St) -> Response {
    crate::events::stream_events(st, true)
}

pub async fn not_found(uri: axum::http::Uri) -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        format!("no such viewer endpoint: {}", uri.path()),
    )
}

// ------------------------------------------------------- admin: /api/share

/// Viewer link for `base` (`http://127.0.0.1:31391`, a tunnel origin, …). The
/// token is in the URL fragment so it never reaches server or tunnel logs.
pub fn viewer_link(base: &str, token: &str) -> String {
    format!("{}/#/?view={token}", base.trim_end_matches('/'))
}

/// `https://<host>` for a recorded view host (`http://` kept for loopback).
fn host_origin(host: &str) -> String {
    let h = hub_store::normalize_host(host);
    if h.contains(':') {
        format!("https://[{h}]")
    } else {
        format!("https://{h}")
    }
}

fn share_view(st: &AppState, cfg: &Config) -> serde_json::Value {
    let local = crate::local_base_url(&Config {
        host: st.addr.ip().to_string(),
        port: st.addr.port(),
        ..Config::default()
    });
    let token = cfg.viewer_token.clone();
    let links: Vec<String> = match &token {
        Some(t) => cfg
            .view_hosts
            .iter()
            .map(|h| viewer_link(&host_origin(h), t))
            .collect(),
        None => Vec::new(),
    };
    json!({
        "enabled": token.is_some(),
        "token": token,
        "local_link": token.as_deref().map(|t| viewer_link(&local, t)),
        "view_hosts": cfg.view_hosts,
        "links": links,
        "ui_served": crate::ui::served(),
        "rate_limit": {"burst": RATE_BURST, "per_sec": RATE_PER_SEC},
    })
}

/// `GET /api/share`
pub async fn get_share(State(st): St) -> Response {
    let cfg = st.config.read().clone();
    Json(share_view(&st, &cfg)).into_response()
}

#[derive(Deserialize, Default)]
pub struct ShareBody {
    /// Replace the current token (old links stop working).
    #[serde(default)]
    rotate: bool,
    /// Record a viewer host name (tunnel hostname).
    #[serde(default)]
    host: Option<String>,
}

/// `POST /api/share`: create the viewer token if missing (or rotate it) and
/// optionally record a view host.
pub async fn post_share(State(st): St, body: Option<Json<ShareBody>>) -> Response {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    let mut cfg = st.config.read().clone();
    if body.rotate {
        cfg.viewer_token = None;
    }
    cfg.ensure_viewer_token();
    if let Some(h) = body.host.as_deref().filter(|h| !h.trim().is_empty()) {
        let name = hub_store::normalize_host(h);
        if name.is_empty() || name.contains(char::is_whitespace) {
            return api_error(StatusCode::BAD_REQUEST, "host must be a host name");
        }
        cfg.add_view_host(&name);
    }
    if let Err(e) = st.save_config(cfg.clone()) {
        return store_err(e);
    }
    tracing::info!(rotated = body.rotate, "viewer sharing enabled");
    Json(share_view(&st, &cfg)).into_response()
}

/// `DELETE /api/share`: revoke the viewer token and forget view hosts.
pub async fn delete_share(State(st): St) -> Response {
    let mut cfg = st.config.read().clone();
    cfg.viewer_token = None;
    cfg.view_hosts.clear();
    if let Err(e) = st.save_config(cfg.clone()) {
        return store_err(e);
    }
    tracing::info!("viewer sharing revoked");
    Json(share_view(&st, &cfg)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn bucket_refills() {
        let rl = RateLimiter::new(3.0, 1.0);
        let t0 = Instant::now();
        for _ in 0..3 {
            assert!(rl.check("a", t0).is_ok());
        }
        assert_eq!(rl.check("a", t0), Err(1));
        // Other keys are independent.
        assert!(rl.check("b", t0).is_ok());
        assert!(rl.check("a", t0 + Duration::from_millis(1100)).is_ok());
        assert!(rl.check("a", t0 + Duration::from_millis(1100)).is_err());
    }

    #[test]
    fn log_redaction() {
        let log = RequestLog {
            account_id: Some("acc_1".into()),
            route_reason: "tier paid (after: openai/x: 401 bad key sk-live-abcdefghijkl)".into(),
            ..Default::default()
        };
        let v = redact_log(log);
        assert_eq!(v.account_id, None);
        assert_eq!(v.route_reason, "tier paid");
        let log = RequestLog {
            error: Some("upstream said: your prompt was …".into()),
            route_reason: "something".into(),
            ..Default::default()
        };
        let v = redact_log(log);
        assert_eq!(v.error.as_deref(), Some(HIDDEN_ERROR));
        assert_eq!(v.route_reason, "");
    }

    #[test]
    fn links_and_hosts() {
        assert_eq!(
            viewer_link("https://a.trycloudflare.com/", "sk-hub-view-x"),
            "https://a.trycloudflare.com/#/?view=sk-hub-view-x"
        );
        assert_eq!(host_origin("Box.tail1.ts.net"), "https://box.tail1.ts.net");
        let hosts = vec!["a.trycloudflare.com".to_string()];
        assert!(view_host_allowed("A.trycloudflare.com:443", &hosts));
        assert!(!view_host_allowed("b.trycloudflare.com", &hosts));
        assert!(!view_host_allowed("", &hosts));
    }
}
