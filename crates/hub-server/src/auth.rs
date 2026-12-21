//! Request guards: Host allowlist (all routes), proxy key (`/v1/*`) and admin
//! token + loopback-only (`/api/*`).
//!
//! The proxy key is copied into client config files, so it only grants proxy
//! access. The admin token never leaves the config file / desktop IPC, and
//! `/api/*` additionally refuses non-loopback peers and requests that went
//! through a reverse proxy or tunnel (`Forwarded` / `X-Forwarded-For`).
//!
//! `/view/api/*` (read-only viewer, ADR-007) takes only the viewer token, is
//! allowed through tunnels and rate-limited. Viewer host names
//! (`view_hosts` / `NINEAIHUB_VIEW_HOSTS`) pass the Host allowlist for
//! `/view/*` and the static web UI only, never for `/api/*`, `/v1/*` or `/health`.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_ir::WireFormat;

use crate::state::AppState;
use crate::util::{api_error, ct_eq};

/// Extra `Host` names accepted (comma-separated), for remote binding.
pub const ALLOWED_HOSTS_ENV: &str = "NINEAIHUB_ALLOWED_HOSTS";

fn bearer(req: &Request) -> Option<&str> {
    let v = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    let v = v.trim();
    let (scheme, token) = v.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        Some(token.trim())
    } else {
        None
    }
}

fn x_api_key(req: &Request) -> Option<&str> {
    req.headers().get("x-api-key")?.to_str().ok().map(str::trim)
}

/// Host name without port or IPv6 brackets, lowercased.
fn host_name(host: &str) -> String {
    let h = host.trim();
    let name = if let Some(rest) = h.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else if h.matches(':').count() == 1 {
        h.split(':').next().unwrap_or("")
    } else {
        h
    };
    name.trim_end_matches('.').to_ascii_lowercase()
}

/// `Host` allowlist (DNS-rebinding defence): loopback names with any port,
/// plus the configured/bound host and [`ALLOWED_HOSTS_ENV`].
pub fn host_allowed(host: &str, configured: &str, bound: IpAddr) -> bool {
    let name = host_name(host);
    if name.is_empty() {
        return false;
    }
    if name == "localhost" || name.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = name.parse::<IpAddr>() {
        if ip.is_loopback() || (!bound.is_unspecified() && ip == bound) {
            return true;
        }
    }
    let configured = host_name(configured);
    if !configured.is_empty() && name == configured {
        return true;
    }
    std::env::var(ALLOWED_HOSTS_ENV)
        .map(|v| v.split(',').any(|h| host_name(h) == name))
        .unwrap_or(false)
}

fn request_host(req: &Request) -> Option<String> {
    if let Some(h) = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
    {
        return Some(h.to_string());
    }
    req.uri().authority().map(|a| a.as_str().to_string())
}

fn proxied(req: &Request) -> bool {
    let h = req.headers();
    h.contains_key(header::FORWARDED)
        || h.contains_key("x-forwarded-for")
        || h.contains_key("x-forwarded-host")
        || h.contains_key("x-real-ip")
}

fn peer_is_loopback(req: &Request) -> bool {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|ci| match ci.0.ip() {
            IpAddr::V4(v4) => v4.is_loopback(),
            IpAddr::V6(v6) => {
                v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
            }
        })
}

fn proxy_format(path: &str) -> WireFormat {
    if path.starts_with("/v1/messages") {
        WireFormat::AnthropicMessages
    } else if path.starts_with("/v1/responses") {
        WireFormat::OpenaiResponses
    } else {
        WireFormat::OpenaiChat
    }
}

fn proxy_error(path: &str, status: StatusCode, msg: &str) -> Response {
    (
        status,
        Json(hub_translate::encode_error(
            proxy_format(path),
            status.as_u16(),
            msg,
        )),
    )
        .into_response()
}

/// Where a `/v1/*` request came from, set by [`require_key`] for the proxy.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestOrigin {
    /// Loopback peer and no reverse-proxy/tunnel headers. CLI bridges (ADR-009)
    /// serve only such requests.
    // TODO(remote-accounts): when hub-issued user keys exist, also require the
    // local owner's key here, so remote users can never reach a subscription.
    pub local: bool,
}

pub async fn require_key(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let is_api = path == "/api" || path.starts_with("/api/");
    let is_proxy = path == "/v1" || path.starts_with("/v1/");
    let is_view = path == "/view" || path.starts_with("/view/");
    // Viewer hosts may reach the viewer API and the static UI, nothing else.
    let view_host_ok = !is_api && !is_proxy && path != "/health";

    // Host allowlist on every route (requests without a Host header are let through).
    if let Some(host) = request_host(&req) {
        let (configured, view_hosts) = {
            let cfg = state.config.read();
            (cfg.host.clone(), cfg.view_hosts.clone())
        };
        if !host_allowed(&host, &configured, state.addr.ip())
            && !(view_host_ok && crate::viewer::view_host_allowed(&host, &view_hosts))
        {
            let msg = format!(
                "9AIHub does not serve Host '{host}'. Use http://127.0.0.1:{} \
                 (or set {ALLOWED_HOSTS_ENV})",
                state.addr.port()
            );
            return if is_proxy {
                proxy_error(&path, StatusCode::MISDIRECTED_REQUEST, &msg)
            } else {
                api_error(StatusCode::MISDIRECTED_REQUEST, msg)
            };
        }
    }

    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }
    if is_view {
        let resp = require_viewer(&state, req, next).await;
        return with_browser_headers(resp, true);
    }
    if !is_api && !is_proxy {
        // /health and static UI assets.
        let resp = next.run(req).await;
        return if path == "/health" {
            resp
        } else {
            with_browser_headers(resp, false)
        };
    }

    if is_api {
        if proxied(&req) || !peer_is_loopback(&req) {
            return api_error(
                StatusCode::FORBIDDEN,
                "the admin API is only available from this computer (loopback, no proxies or tunnels)",
            );
        }
        let token = state.admin_token();
        if bearer(&req).is_some_and(|t| ct_eq(t, &token)) {
            return next.run(req).await;
        }
        return api_error(
            StatusCode::UNAUTHORIZED,
            "missing or invalid admin token (Authorization: Bearer <admin token>; \
             see `9aihub key --show`). The proxy API key is not accepted here",
        );
    }

    let key = state.api_key();
    let ok = bearer(&req).is_some_and(|t| ct_eq(t, &key))
        || x_api_key(&req).is_some_and(|t| ct_eq(t, &key));
    if ok {
        let origin = RequestOrigin {
            local: peer_is_loopback(&req) && !proxied(&req),
        };
        let mut req = req;
        req.extensions_mut().insert(origin);
        return next.run(req).await;
    }
    proxy_error(
        &path,
        StatusCode::UNAUTHORIZED,
        "invalid 9AIHub API key: send the local proxy key (`9aihub key --show`) as \
         `Authorization: Bearer <key>` or `x-api-key`",
    )
}

/// Viewer token check + per-token rate limit for `/view/*`. Tunnels and
/// proxies are allowed. Neither the admin token nor the proxy key is accepted.
async fn require_viewer(state: &AppState, req: Request, next: Next) -> Response {
    let now = std::time::Instant::now();
    let presented = bearer(&req).map(str::to_string);
    let token = state.viewer_token();
    let ok = match (&token, &presented) {
        (Some(t), Some(p)) => ct_eq(p, t),
        _ => false,
    };
    // Valid tokens get their own bucket; every failed attempt shares one, so
    // guessing is throttled as well.
    let bucket = if ok { "viewer" } else { "!unauthenticated" };
    if let Err(secs) = state.view_limiter.check(bucket, now) {
        let mut resp = api_error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many viewer requests; slow down",
        );
        if let Ok(v) = HeaderValue::from_str(&secs.to_string()) {
            resp.headers_mut().insert(header::RETRY_AFTER, v);
        }
        return resp;
    }
    if ok {
        return next.run(req).await;
    }
    if token.is_none() {
        return api_error(
            StatusCode::FORBIDDEN,
            "dashboard sharing is off (run `9aihub share` on the hub's computer)",
        );
    }
    api_error(
        StatusCode::UNAUTHORIZED,
        "missing or invalid viewer token (Authorization: Bearer sk-hub-view-…). \
         Admin tokens and proxy keys are not accepted here",
    )
}

/// Hardening headers for browser-facing responses (viewer API + static UI).
fn with_browser_headers(mut resp: Response, no_store: bool) -> Response {
    let h = resp.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if no_store && !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_allowlist() {
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        for h in [
            "127.0.0.1:31391",
            "localhost:1",
            "LOCALHOST",
            "[::1]:31391",
            "127.0.0.1",
            "app.localhost:80",
        ] {
            assert!(host_allowed(h, "127.0.0.1", lo), "{h}");
        }
        for h in ["evil.example", "evil.example:31391", "10.0.0.2:31391", ""] {
            assert!(!host_allowed(h, "127.0.0.1", lo), "{h}");
        }
        // Remote binding: the configured host and the bound IP are accepted.
        let lan: IpAddr = "192.168.1.5".parse().unwrap();
        assert!(host_allowed("192.168.1.5:31391", "192.168.1.5", lan));
        assert!(host_allowed("hub.lan:31391", "hub.lan", lan));
        let any: IpAddr = "0.0.0.0".parse().unwrap();
        assert!(!host_allowed("0.0.0.0:1", "127.0.0.1", any));
    }
}
