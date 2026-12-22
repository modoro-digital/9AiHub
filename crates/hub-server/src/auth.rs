//! Request guards (ADR-005, ADR-007, ADR-008).
//!
//! Every request is first classified as **local** (direct, no forwarding
//! headers, not addressed to a public host name) or **public** (came through
//! `cloudflared`, any reverse proxy, or names the public host). Then:
//!
//! | Surface | Local | Public |
//! |---|---|---|
//! | static UI, `/auth/*` | anonymous | anonymous (no data) |
//! | `/health` | anonymous | 401 |
//! | `/api/*` | admin token (loopback, no proxies) or session | owner session only (`/api/me/*`: any session) |
//! | `/view/api/*` | viewer token | 403 |
//! | `/v1/*` | owner proxy key, hub key, session + key id | hub key, session + key id; owner key only if allowed |
//!
//! Host allowlist (DNS-rebinding defence) on every route: loopback names, the
//! configured host, `NINEAIHUB_ALLOWED_HOSTS`, plus the public hostname and
//! quick-tunnel hosts **only while public access is enabled**.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_ir::WireFormat;
use hub_store::{ApiKey, User, UserRole};

use crate::crypto::sha256_hex;
use crate::state::AppState;
use crate::util::{api_error, ct_eq, now_ms};

/// Extra `Host` names accepted (comma-separated), for remote binding.
pub const ALLOWED_HOSTS_ENV: &str = "NINEAIHUB_ALLOWED_HOSTS";
/// Session cookie on HTTPS (public host): `__Host-` prefix pins it to the exact origin.
pub const SECURE_COOKIE: &str = "__Host-9aihub_session";
/// Session cookie on plain-http localhost (browsers drop `Secure` cookies there).
pub const PLAIN_COOKIE: &str = "9aihub_session";
/// Header carrying the session's CSRF token on state-changing requests.
pub const CSRF_HEADER: &str = "x-csrf-token";
/// Header naming the hub key a signed-in browser uses for `/v1` (Chat).
pub const KEY_ID_HEADER: &str = "x-9aihub-key-id";
/// Idle timeout of a session.
pub const SESSION_IDLE_MS: i64 = 12 * 3_600_000;
/// Absolute session lifetime.
pub const SESSION_TTL_MS: i64 = 7 * 86_400_000;

/// Where a request came from (inserted into request extensions).
#[derive(Debug, Clone)]
pub struct Origin {
    /// Came through a tunnel/proxy or addressed the public host name.
    pub public: bool,
    /// Client IP for the audit log ([`client_ip`]).
    pub ip: Option<String>,
    /// The browser used HTTPS (cookie gets `Secure` + `__Host-`).
    pub https: bool,
}

/// A signed-in dashboard session.
#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub user: User,
    pub id_hash: String,
    pub csrf: String,
    pub expires_at_ms: i64,
}

/// Who made the request (inserted into request extensions).
#[derive(Debug, Clone)]
pub enum Principal {
    /// Local admin token (desktop app / CLI).
    AdminToken,
    /// Cookie session (owner or basic user).
    Session(Arc<SessionInfo>),
    /// Read-only viewer token (local/LAN only).
    Viewer,
    /// The owner's local proxy key.
    ProxyKey,
    /// A hub-issued key (`sk-hub-u-…`), presented directly or chosen by a
    /// signed-in browser (`via_session`).
    HubKey {
        key: Arc<ApiKey>,
        via_session: Option<Arc<SessionInfo>>,
    },
}

impl Principal {
    /// Actor label for the audit log.
    pub fn actor(&self) -> String {
        match self {
            Self::AdminToken => "admin-token".into(),
            Self::Session(s) => format!("{}:{}", s.user.role.as_str(), s.user.username),
            Self::Viewer => "viewer".into(),
            Self::ProxyKey => "proxy-key".into(),
            Self::HubKey { key, .. } => format!("key:{}", key.id),
        }
    }

    pub fn session(&self) -> Option<&Arc<SessionInfo>> {
        match self {
            Self::Session(s) => Some(s),
            Self::HubKey { via_session, .. } => via_session.as_ref(),
            _ => None,
        }
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let v = v.trim();
    let (scheme, token) = v.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        Some(token.trim())
    } else {
        None
    }
}

fn x_api_key(headers: &HeaderMap) -> Option<&str> {
    headers.get("x-api-key")?.to_str().ok().map(str::trim)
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

/// `Host` allowlist for local names: loopback names with any port, plus the
/// configured/bound host and [`ALLOWED_HOSTS_ENV`].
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

/// Request went through a reverse proxy or tunnel.
fn proxied(h: &HeaderMap) -> bool {
    h.contains_key(header::FORWARDED)
        || h.contains_key("x-forwarded-for")
        || h.contains_key("x-forwarded-host")
        || h.contains_key("x-forwarded-proto")
        || h.contains_key("x-real-ip")
        || h.contains_key("cf-connecting-ip")
        || h.contains_key("cf-ray")
}

fn peer(req: &Request) -> Option<IpAddr> {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip())
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// Client IP for logs: `CF-Connecting-IP` is trusted **only** when the TCP
/// peer is loopback (i.e. `cloudflared` on this machine); otherwise the peer.
pub fn client_ip(peer: Option<IpAddr>, headers: &HeaderMap) -> Option<String> {
    let peer = peer?;
    if is_loopback(peer) {
        if let Some(ip) = headers
            .get("cf-connecting-ip")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .and_then(|v| v.parse::<IpAddr>().ok())
        {
            return Some(ip.to_string());
        }
    }
    Some(peer.to_string())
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

pub(crate) fn proxy_error(path: &str, status: StatusCode, msg: &str) -> Response {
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

/// Session token from the `Cookie` header (either cookie name).
pub fn session_cookie(headers: &HeaderMap) -> Option<String> {
    for v in headers.get_all(header::COOKIE) {
        let Ok(v) = v.to_str() else { continue };
        for part in v.split(';') {
            let Some((k, val)) = part.trim().split_once('=') else {
                continue;
            };
            if (k == SECURE_COOKIE || k == PLAIN_COOKIE) && !val.is_empty() {
                return Some(val.trim().to_string());
            }
        }
    }
    None
}

/// Resolve the session cookie to a live session (expiry, idle timeout and
/// disabled users are checked; `last_seen` is refreshed at most once a minute).
pub fn resolve_session(st: &AppState, headers: &HeaderMap) -> Option<Arc<SessionInfo>> {
    let token = session_cookie(headers)?;
    let hash = sha256_hex(&token);
    let (s, user) = st.store.session(&hash).ok()??;
    let now = now_ms();
    if s.expires_at_ms <= now || s.last_seen_ms + SESSION_IDLE_MS <= now || user.disabled {
        let _ = st.store.delete_session(&hash);
        return None;
    }
    if now - s.last_seen_ms > 60_000 {
        let _ = st.store.touch_session(&hash, now);
    }
    Some(Arc::new(SessionInfo {
        user,
        id_hash: hash,
        csrf: s.csrf,
        expires_at_ms: s.expires_at_ms,
    }))
}

fn unsafe_method(m: &Method) -> bool {
    !matches!(*m, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// CSRF defence for cookie-authenticated, state-changing requests: the
/// session's CSRF token in [`CSRF_HEADER`], and an `Origin` (when sent) that
/// matches the `Host`.
pub fn csrf_ok(headers: &HeaderMap, s: &SessionInfo) -> bool {
    let token_ok = headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| ct_eq(t.trim(), &s.csrf));
    if !token_ok {
        return false;
    }
    match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        None => true,
        Some(origin) => {
            let host = headers
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                .map(host_name)
                .unwrap_or_default();
            let o = hub_store::normalize_host(origin);
            !o.is_empty() && o == host
        }
    }
}

fn csrf_error() -> Response {
    api_error(
        StatusCode::FORBIDDEN,
        "missing or invalid CSRF token (send the X-CSRF-Token from GET /auth/session)",
    )
}

/// Classify a request: public (tunnel/proxy/public host) or local.
fn origin_of(req: &Request, public_hosts: &[String]) -> Origin {
    let h = req.headers();
    let host = request_host(req).map(|h| host_name(&h)).unwrap_or_default();
    let on_public_host = !host.is_empty() && public_hosts.contains(&host);
    let public = proxied(h) || on_public_host;
    let https = h
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("https"))
        || h.get("cf-visitor")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("https"))
        || (public && on_public_host);
    Origin {
        public,
        ip: client_ip(peer(req), h),
        https,
    }
}

pub async fn require_key(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    let is_api = path == "/api" || path.starts_with("/api/");
    let is_proxy = path == "/v1" || path.starts_with("/v1/");
    let is_view = path == "/view" || path.starts_with("/view/");
    let is_auth = path == "/auth" || path.starts_with("/auth/");

    let (configured, public_enabled, public_hosts) = {
        let cfg = state.config.read();
        let env = std::env::var(crate::viewer::VIEW_HOSTS_ENV).unwrap_or_default();
        let hosts: Vec<String> = cfg
            .public
            .hosts(&cfg.view_hosts)
            .chain(env.split(','))
            .map(hub_store::normalize_host)
            .filter(|h| !h.is_empty())
            .collect();
        (cfg.host.clone(), cfg.public.enabled, hosts)
    };

    // Host allowlist on every route (requests without a Host header are let through).
    if let Some(host) = request_host(&req) {
        let name = host_name(&host);
        let public_ok = public_enabled && public_hosts.contains(&name);
        if !host_allowed(&host, &configured, state.addr.ip()) && !public_ok {
            let msg = format!(
                "9AIHub does not serve Host '{host}'. Use http://127.0.0.1:{} \
                 (or set {ALLOWED_HOSTS_ENV}; public host names work only while public access is on)",
                state.addr.port()
            );
            return if is_proxy {
                proxy_error(&path, StatusCode::MISDIRECTED_REQUEST, &msg)
            } else {
                api_error(StatusCode::MISDIRECTED_REQUEST, msg)
            };
        }
    }

    let origin = origin_of(&req, &public_hosts);
    let public = origin.public;
    req.extensions_mut().insert(origin);

    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }
    if is_auth {
        let resp = next.run(req).await;
        return with_browser_headers(resp, true);
    }
    if is_view {
        if public {
            return with_browser_headers(
                api_error(
                    StatusCode::FORBIDDEN,
                    "view-only links work only on this computer or its local network. \
                     Sign in with an account instead",
                ),
                true,
            );
        }
        let resp = require_viewer(&state, req, next).await;
        return with_browser_headers(resp, true);
    }
    if !is_api && !is_proxy {
        if path == "/health" {
            if public {
                return api_error(StatusCode::UNAUTHORIZED, "sign in required");
            }
            return next.run(req).await;
        }
        // Static UI assets (contain no data).
        let resp = next.run(req).await;
        return with_browser_headers(resp, false);
    }

    if is_api {
        let resp = require_api(&state, public, req, next).await;
        return with_browser_headers(resp, true);
    }
    require_proxy(&state, public, &path, req, next).await
}

async fn require_api(
    state: &Arc<AppState>,
    public: bool,
    mut req: Request,
    next: Next,
) -> Response {
    let loopback = peer(&req).is_some_and(is_loopback);
    let token = bearer(req.headers()).map(str::to_string);
    if let Some(t) = token.as_deref() {
        if !public && loopback && !proxied(req.headers()) && ct_eq(t, &state.admin_token()) {
            req.extensions_mut().insert(Principal::AdminToken);
            return audited(state, req, next).await;
        }
    }
    let session = resolve_session(state, req.headers());
    let Some(session) = session else {
        if public || !loopback || proxied(req.headers()) {
            if token.is_some() {
                return api_error(
                    StatusCode::FORBIDDEN,
                    "the admin token works only on this computer (loopback, no proxies or \
                     tunnels). Sign in with the owner account instead",
                );
            }
            return api_error(StatusCode::UNAUTHORIZED, "sign in required");
        }
        return api_error(
            StatusCode::UNAUTHORIZED,
            "missing or invalid admin token (Authorization: Bearer <admin token>; \
             see `9aihub key --show`). The proxy API key is not accepted here",
        );
    };
    if unsafe_method(req.method()) && !csrf_ok(req.headers(), &session) {
        return csrf_error();
    }
    let path = req.uri().path();
    let me = path == "/api/me" || path.starts_with("/api/me/");
    if session.user.role != UserRole::Owner && !me {
        return api_error(
            StatusCode::FORBIDDEN,
            "this account can only see its own keys and usage",
        );
    }
    req.extensions_mut().insert(Principal::Session(session));
    audited(state, req, next).await
}

/// Run an `/api` request and audit it when it changes state.
async fn audited(state: &Arc<AppState>, req: Request, next: Next) -> Response {
    if !unsafe_method(req.method()) {
        return next.run(req).await;
    }
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let actor = req
        .extensions()
        .get::<Principal>()
        .map(Principal::actor)
        .unwrap_or_else(|| "anonymous".into());
    let ip = req.extensions().get::<Origin>().and_then(|o| o.ip.clone());
    let resp = next.run(req).await;
    let (action, target) = crate::audit::action_for(&method, &path);
    let status = resp.status();
    state.audit(crate::audit::Entry {
        actor,
        ip,
        action,
        target,
        detail: (!status.is_success()).then(|| format!("HTTP {}", status.as_u16())),
        ok: status.is_success(),
    });
    resp
}

/// Where a `/v1/*` request came from, set by [`require_key`] for the proxy.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestOrigin {
    /// The owner's local proxy key, a loopback peer, no reverse-proxy/tunnel
    /// headers and not addressed to a public host name. CLI bridges (ADR-009)
    /// serve only such requests: hub-issued keys and remote users never reach a
    /// subscription.
    pub local: bool,
}

async fn require_proxy(
    state: &Arc<AppState>,
    public: bool,
    path: &str,
    mut req: Request,
    next: Next,
) -> Response {
    let presented = bearer(req.headers())
        .or_else(|| x_api_key(req.headers()))
        .map(str::to_string);
    if let Some(t) = presented {
        if t.starts_with(hub_store::HUB_KEY_PREFIX) {
            return match crate::keys::authenticate(state, &t) {
                Ok(key) => {
                    req.extensions_mut().insert(Principal::HubKey {
                        key,
                        via_session: None,
                    });
                    next.run(req).await
                }
                Err((status, msg)) => proxy_error(path, status, &msg),
            };
        }
        if ct_eq(&t, &state.api_key()) {
            let allow = state.config.read().public.allow_owner_key;
            if public && !allow {
                return proxy_error(
                    path,
                    StatusCode::UNAUTHORIZED,
                    "the hub owner's local proxy key is not accepted on the public host name. \
                     Use a hub-issued key (sk-hub-u-…)",
                );
            }
            let origin = RequestOrigin {
                local: !public && peer(&req).is_some_and(is_loopback) && !proxied(req.headers()),
            };
            req.extensions_mut().insert(Principal::ProxyKey);
            req.extensions_mut().insert(origin);
            return next.run(req).await;
        }
        return proxy_error(
            path,
            StatusCode::UNAUTHORIZED,
            "invalid 9AIHub API key: send a hub key (sk-hub-u-…) or, on this computer, the \
             local proxy key (`9aihub key --show`) as `Authorization: Bearer <key>` or `x-api-key`",
        );
    }
    // A signed-in browser (Chat) picks one of its keys by id.
    if let Some(session) = resolve_session(state, req.headers()) {
        if unsafe_method(req.method()) && !csrf_ok(req.headers(), &session) {
            return proxy_error(path, StatusCode::FORBIDDEN, "missing or invalid CSRF token");
        }
        let key_id = req
            .headers()
            .get(KEY_ID_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        if key_id.is_empty() {
            return proxy_error(
                path,
                StatusCode::UNAUTHORIZED,
                "choose one of your hub keys (X-9AIHub-Key-Id) to send requests from the dashboard",
            );
        }
        return match crate::keys::authenticate_session_key(state, &session, &key_id) {
            Ok(key) => {
                req.extensions_mut().insert(Principal::HubKey {
                    key,
                    via_session: Some(session),
                });
                next.run(req).await
            }
            Err((status, msg)) => proxy_error(path, status, &msg),
        };
    }
    proxy_error(
        path,
        StatusCode::UNAUTHORIZED,
        "missing 9AIHub API key: send a hub key (sk-hub-u-…) or, on this computer, the local \
         proxy key (`9aihub key --show`) as `Authorization: Bearer <key>` or `x-api-key`",
    )
}

/// Viewer token check + per-token rate limit for `/view/*` (local/LAN only).
/// Neither the admin token nor the proxy key is accepted.
async fn require_viewer(state: &AppState, mut req: Request, next: Next) -> Response {
    let now = std::time::Instant::now();
    let presented = bearer(req.headers()).map(str::to_string);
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
        req.extensions_mut().insert(Principal::Viewer);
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

/// Hardening headers for browser-facing responses.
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

    #[test]
    fn client_ip_trusts_cf_header_only_from_loopback() {
        let mut h = HeaderMap::new();
        h.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.9"));
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let lo6: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        let lan: IpAddr = "192.168.1.20".parse().unwrap();
        assert_eq!(client_ip(Some(lo), &h).as_deref(), Some("203.0.113.9"));
        assert_eq!(client_ip(Some(lo6), &h).as_deref(), Some("203.0.113.9"));
        // A LAN peer cannot spoof its address with the header.
        assert_eq!(client_ip(Some(lan), &h).as_deref(), Some("192.168.1.20"));
        // Garbage in the header is ignored.
        h.insert("cf-connecting-ip", HeaderValue::from_static("not-an-ip"));
        assert_eq!(client_ip(Some(lo), &h).as_deref(), Some("127.0.0.1"));
        assert_eq!(client_ip(None, &h), None);
    }

    #[test]
    fn cookies_and_csrf() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=b; __Host-9aihub_session=tok123; c=d"),
        );
        assert_eq!(session_cookie(&h).as_deref(), Some("tok123"));
        let s = SessionInfo {
            user: User {
                id: "u".into(),
                username: "u".into(),
                role: UserRole::User,
                disabled: false,
                totp_enabled: false,
                created_at_ms: 0,
                last_login_ms: None,
                locked_until_ms: 0,
                failed_logins: 0,
                totp_last_step: 0,
            },
            id_hash: "x".into(),
            csrf: "csrf-1".into(),
            expires_at_ms: 0,
        };
        assert!(!csrf_ok(&h, &s));
        h.insert(CSRF_HEADER, HeaderValue::from_static("csrf-1"));
        h.insert(header::HOST, HeaderValue::from_static("hub.example.com"));
        assert!(csrf_ok(&h, &s));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://hub.example.com"),
        );
        assert!(csrf_ok(&h, &s));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!csrf_ok(&h, &s));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://hub.example.com"),
        );
        h.insert(CSRF_HEADER, HeaderValue::from_static("csrf-2"));
        assert!(!csrf_ok(&h, &s));
    }
}
