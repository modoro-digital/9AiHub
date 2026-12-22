//! Public access through Cloudflare (ADR-008): runs and supervises
//! `cloudflared`, and the owner's `/api/public` endpoints.
//!
//! `cloudflared` is detected on `PATH` and never bundled or downloaded. The
//! tunnel token goes to `cloudflared` through `TUNNEL_TOKEN` (not argv, so it
//! does not show in `ps`). Public access is off by default; while it is off the
//! public host names fail the Host allowlist even if a tunnel still runs.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_store::{PublicConfig, PublicMode, UserRole};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::admin::store_err;
use crate::cloudflare::{self, Client, Zone};
use crate::state::AppState;
use crate::util::{api_error, now_ms};

type St = State<Arc<AppState>>;

/// Secret-store id of the Cloudflare API token.
pub const CF_TOKEN_ID: &str = "cloudflare-api-token";
/// Secret-store id of the named tunnel's run token.
pub const TUNNEL_TOKEN_ID: &str = "cloudflare-tunnel-token";

pub const CLOUDFLARED_HINT: &str = "cloudflared is not installed (9AIHub never downloads it). Install it, then start public access again:
  macOS    brew install cloudflared
  Windows  winget install --id Cloudflare.cloudflared
  Linux    https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/";

/// Find `name` on `PATH` (with `PATHEXT` on Windows). We never download tools.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path).find_map(|dir| {
        exts.iter().find_map(|ext| {
            let p = dir.join(format!("{name}{ext}"));
            is_executable(&p).then_some(p)
        })
    })
}

fn is_executable(p: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(p) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// The `https://<name>.trycloudflare.com` URL in a `cloudflared` log line.
pub fn trycloudflare_url(line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(i) = rest.find("https://") {
        let cand: String = rest[i..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-'))
            .collect();
        let host = cand.trim_start_matches("https://").trim_end_matches('/');
        if host.ends_with(".trycloudflare.com")
            && host != "api.trycloudflare.com"
            && !host.contains('/')
        {
            return Some(format!("https://{host}"));
        }
        rest = &rest[i + "https://".len()..];
    }
    None
}

/// State of the supervised `cloudflared`.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct TunnelStatus {
    /// `stopped`, `starting`, `running`, `error`, `not_installed`.
    pub state: String,
    pub message: Option<String>,
    /// Public URL once known.
    pub url: Option<String>,
    pub pid: Option<u32>,
    pub since_ms: i64,
}

/// Supervisor for one `cloudflared` child.
#[derive(Default)]
pub struct PublicRuntime {
    child: tokio::sync::Mutex<Option<tokio::process::Child>>,
    status: RwLock<TunnelStatus>,
    generation: AtomicU64,
    /// Test/advanced override of the `cloudflared` binary.
    pub(crate) binary: RwLock<Option<PathBuf>>,
    /// Cloudflare API base (tests point it at a mock).
    pub(crate) api_base: RwLock<Option<String>>,
}

impl PublicRuntime {
    pub fn status(&self) -> TunnelStatus {
        let s = self.status.read().clone();
        if s.state.is_empty() {
            TunnelStatus {
                state: "stopped".into(),
                ..Default::default()
            }
        } else {
            s
        }
    }

    fn set(&self, generation: u64, f: impl FnOnce(&mut TunnelStatus)) {
        if self.generation.load(Ordering::SeqCst) == generation {
            f(&mut self.status.write());
        }
    }

    pub fn cloudflared(&self) -> Option<PathBuf> {
        if let Some(p) = self.binary.read().clone() {
            return is_executable(&p).then_some(p);
        }
        find_on_path("cloudflared")
    }

    pub fn api_base(&self) -> String {
        self.api_base
            .read()
            .clone()
            .unwrap_or_else(|| cloudflare::API_BASE.to_string())
    }

    /// Kill `cloudflared` (if running) and mark the tunnel stopped.
    pub async fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(mut c) = self.child.lock().await.take() {
            let _ = c.kill().await;
        }
        *self.status.write() = TunnelStatus {
            state: "stopped".into(),
            since_ms: now_ms(),
            ..Default::default()
        };
    }
}

/// Local origin `cloudflared` forwards to.
pub fn service_url(st: &AppState) -> String {
    let ip = st.addr.ip();
    let host = if ip.is_unspecified() {
        "127.0.0.1".to_string()
    } else if ip.is_ipv6() {
        format!("[{ip}]")
    } else {
        ip.to_string()
    };
    format!("http://{host}:{}", st.addr.port())
}

/// (Re)start `cloudflared` for the current config. Never fails: problems end
/// up in [`TunnelStatus`].
pub async fn start_tunnel(st: &Arc<AppState>) {
    let rt = &st.public;
    rt.stop().await;
    let generation = rt.generation.load(Ordering::SeqCst);
    let cfg = st.config.read().public.clone();
    if !cfg.enabled || st.server_mode().is_some() {
        return;
    }
    let Some(bin) = rt.cloudflared() else {
        rt.set(generation, |s| {
            *s = TunnelStatus {
                state: "not_installed".into(),
                message: Some(CLOUDFLARED_HINT.into()),
                url: cfg.hostname.as_ref().map(|h| format!("https://{h}")),
                pid: None,
                since_ms: now_ms(),
            }
        });
        return;
    };
    let mut cmd = tokio::process::Command::new(&bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let url = match cfg.mode {
        PublicMode::Named => {
            let token = st.secrets.get(TUNNEL_TOKEN_ID).ok().flatten();
            let Some(token) = token else {
                rt.set(generation, |s| {
                    *s = TunnelStatus {
                        state: "error".into(),
                        message: Some(
                            "no tunnel token stored; run the Cloudflare setup again".into(),
                        ),
                        since_ms: now_ms(),
                        ..Default::default()
                    }
                });
                return;
            };
            cmd.args(["tunnel", "--no-autoupdate", "run"])
                .env("TUNNEL_TOKEN", token);
            cfg.hostname.as_ref().map(|h| format!("https://{h}"))
        }
        PublicMode::Quick => {
            cmd.args(["tunnel", "--no-autoupdate", "--url", &service_url(st)]);
            None
        }
    };
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            rt.set(generation, |s| {
                *s = TunnelStatus {
                    state: "error".into(),
                    message: Some(format!("cannot start {}: {e}", bin.display())),
                    since_ms: now_ms(),
                    ..Default::default()
                }
            });
            return;
        }
    };
    let pid = child.id();
    rt.set(generation, |s| {
        *s = TunnelStatus {
            state: "starting".into(),
            message: None,
            url: url.clone(),
            pid,
            since_ms: now_ms(),
        }
    });
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    for r in [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        child
            .stderr
            .take()
            .map(|o| Box::new(o) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let tx = tx.clone();
        tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;
            let mut lines = tokio::io::BufReader::new(r).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    *rt.child.lock().await = Some(child);

    let st2 = st.clone();
    tokio::spawn(async move {
        let rt = &st2.public;
        let mut last = String::new();
        while let Some(line) = rx.recv().await {
            if rt.generation.load(Ordering::SeqCst) != generation {
                continue; // drain
            }
            if cfg.mode == PublicMode::Quick {
                if let Some(u) = trycloudflare_url(&line) {
                    let host = hub_store::normalize_host(&u);
                    let mut c = st2.config.read().clone();
                    if c.public.enabled && c.add_view_host(&host) {
                        if let Err(e) = st2.save_config(c) {
                            tracing::warn!(error = %e, "cannot record quick tunnel host");
                        }
                    }
                    rt.set(generation, |s| {
                        s.state = "running".into();
                        s.url = Some(u.clone());
                    });
                    tracing::info!(url = %u, "public access via Cloudflare quick tunnel");
                }
            } else if line.contains("Registered tunnel connection") {
                rt.set(generation, |s| s.state = "running".into());
            }
            if line.contains("ERR") {
                last = crate::util::scrub(&line);
            }
        }
        // Output closed: the process ended.
        // Never hold the child lock across an await on the process: `stop`
        // needs it to kill the child.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let code = {
            let mut g = rt.child.lock().await;
            match g.as_mut() {
                Some(c) => c.try_wait().ok().flatten().map(|s| s.to_string()),
                None => None,
            }
        };
        rt.set(generation, |s| {
            s.state = "error".into();
            s.pid = None;
            s.message = Some(format!(
                "cloudflared exited{}{}",
                code.map(|c| format!(" ({c})")).unwrap_or_default(),
                if last.is_empty() {
                    String::new()
                } else {
                    format!(": {last}")
                }
            ));
        });
    });
}

// ------------------------------------------------------------- handlers

#[derive(Serialize)]
struct PublicView {
    enabled: bool,
    mode: PublicMode,
    hostname: Option<String>,
    zone_name: Option<String>,
    zone_id: Option<String>,
    tunnel_id: Option<String>,
    /// Quick-tunnel host names currently allowed.
    quick_hosts: Vec<String>,
    allow_owner_key: bool,
    /// A Cloudflare API token is stored (the token itself is never returned).
    has_api_token: bool,
    owner: Option<String>,
    cloudflared: Option<String>,
    tunnel: TunnelStatus,
    service: String,
}

fn view(st: &AppState) -> PublicView {
    let cfg = st.config.read().clone();
    PublicView {
        enabled: cfg.public.enabled,
        mode: cfg.public.mode,
        hostname: cfg.public.hostname.clone(),
        zone_name: cfg.public.zone_name.clone(),
        zone_id: cfg.public.zone_id.clone(),
        tunnel_id: cfg.public.tunnel_id.clone(),
        quick_hosts: cfg.view_hosts.clone(),
        allow_owner_key: cfg.public.allow_owner_key,
        has_api_token: st.secrets.get(CF_TOKEN_ID).ok().flatten().is_some(),
        owner: st.store.owner().ok().flatten().map(|u| u.username),
        cloudflared: st.public.cloudflared().map(|p| p.display().to_string()),
        tunnel: st.public.status(),
        service: service_url(st),
    }
}

/// `GET /api/public`
pub async fn get(State(st): St) -> Response {
    Json(view(&st)).into_response()
}

fn cf_err(e: cloudflare::CfError) -> Response {
    let status = match &e {
        cloudflare::CfError::Api { status, .. } if *status == 401 || *status == 403 => {
            StatusCode::BAD_REQUEST
        }
        _ => StatusCode::BAD_GATEWAY,
    };
    api_error(status, e.to_string())
}

fn client(st: &AppState, token: Option<&str>) -> Result<Client, Response> {
    let token = match token.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => t.to_string(),
        None => st.secrets.get(CF_TOKEN_ID).ok().flatten().ok_or_else(|| {
            api_error(
                StatusCode::BAD_REQUEST,
                "paste a Cloudflare API token first",
            )
        })?,
    };
    Ok(Client::new(&st.public.api_base(), &token))
}

#[derive(Deserialize)]
pub struct TokenBody {
    token: String,
}

/// `POST /api/public/token`: verify (by listing zones) and store the token.
pub async fn set_token(State(st): St, Json(b): Json<TokenBody>) -> Response {
    let c = match client(&st, Some(&b.token)) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let zones = match c.zones().await {
        Ok(z) => z,
        Err(e) => return cf_err(e),
    };
    if let Err(e) = st.secrets.set(CF_TOKEN_ID, b.token.trim()) {
        return store_err(e);
    }
    Json(json!({ "zones": zones })).into_response()
}

/// `DELETE /api/public/token`: forget the stored Cloudflare API token.
pub async fn delete_token(State(st): St) -> Response {
    if let Err(e) = st.secrets.delete(CF_TOKEN_ID) {
        return store_err(e);
    }
    Json(view(&st)).into_response()
}

/// `GET /api/public/zones` (stored token).
pub async fn zones(State(st): St) -> Response {
    let c = match client(&st, None) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match c.zones().await {
        Ok(z) => Json(json!({ "zones": z })).into_response(),
        Err(e) => cf_err(e),
    }
}

#[derive(Deserialize)]
pub struct OwnerBody {
    username: String,
    password: String,
}

/// An owner must exist before anything goes public; create it from `owner`.
async fn ensure_owner(st: &AppState, owner: Option<OwnerBody>) -> Result<(), Response> {
    if matches!(st.store.owner(), Ok(Some(_))) {
        return Ok(());
    }
    let Some(o) = owner else {
        return Err(api_error(
            StatusCode::CONFLICT,
            "create the owner account first (username + password): nothing on the public host \
             works without signing in",
        ));
    };
    let store = st.store.clone();
    match tokio::task::spawn_blocking(move || {
        crate::accounts::create_user(&store, &o.username, &o.password, UserRole::Owner)
    })
    .await
    {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(api_error(StatusCode::BAD_REQUEST, e)),
        Err(e) => Err(api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct SetupBody {
    zone_id: String,
    #[serde(default)]
    subdomain: String,
    /// Optional: a new API token (stored when setup succeeds).
    token: Option<String>,
    owner: Option<OwnerBody>,
    #[serde(default)]
    allow_owner_key: bool,
}

/// `POST /api/public/setup`: named tunnel + DNS on the owner's zone, then start.
pub async fn setup(State(st): St, Json(b): Json<SetupBody>) -> Response {
    if let Err(r) = ensure_owner(&st, b.owner).await {
        return r;
    }
    let c = match client(&st, b.token.as_deref()) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let zones = match c.zones().await {
        Ok(z) => z,
        Err(e) => return cf_err(e),
    };
    let Some(zone): Option<Zone> = zones.into_iter().find(|z| z.id == b.zone_id) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "that zone is not visible to this token",
        );
    };
    let host = match cloudflare::fqdn(&b.subdomain, &zone.name) {
        Ok(h) => h,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };
    // Replace an earlier named setup.
    teardown_named(&st, &c).await;
    let created = match c.setup_named(&zone, &host, &service_url(&st)).await {
        Ok(x) => x,
        Err(e) => return cf_err(e),
    };
    if let Some(t) = b.token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        if let Err(e) = st.secrets.set(CF_TOKEN_ID, t) {
            return store_err(e);
        }
    }
    if let Err(e) = st.secrets.set(TUNNEL_TOKEN_ID, &created.tunnel_token) {
        return store_err(e);
    }
    let mut cfg = st.config.read().clone();
    cfg.public = PublicConfig {
        enabled: true,
        mode: PublicMode::Named,
        hostname: Some(host),
        account_id: Some(zone.account_id.clone()),
        zone_id: Some(zone.id.clone()),
        zone_name: Some(zone.name.clone()),
        tunnel_id: Some(created.tunnel_id),
        dns_record_id: Some(created.dns_record_id),
        allow_owner_key: b.allow_owner_key,
    };
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    start_tunnel(&st).await;
    Json(view(&st)).into_response()
}

/// Delete the named tunnel's DNS record and tunnel (best effort) and forget them.
async fn teardown_named(st: &AppState, c: &Client) -> Vec<String> {
    let p = st.config.read().public.clone();
    let mut errors = Vec::new();
    if let (Some(zone), Some(rec)) = (&p.zone_id, &p.dns_record_id) {
        if let Err(e) = c.delete_dns(zone, rec).await {
            errors.push(e.to_string());
        }
    }
    if let (Some(acc), Some(t)) = (&p.account_id, &p.tunnel_id) {
        if let Err(e) = c.delete_tunnel(acc, t).await {
            errors.push(e.to_string());
        }
    }
    let _ = st.secrets.delete(TUNNEL_TOKEN_ID);
    let mut cfg = st.config.read().clone();
    cfg.public.tunnel_id = None;
    cfg.public.dns_record_id = None;
    cfg.public.hostname = None;
    let _ = st.save_config(cfg);
    errors
}

#[derive(Deserialize, Default)]
pub struct QuickBody {
    owner: Option<OwnerBody>,
}

/// `POST /api/public/quick`: random `*.trycloudflare.com` URL (no domain needed).
pub async fn quick(State(st): St, body: Option<Json<QuickBody>>) -> Response {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    if let Err(r) = ensure_owner(&st, b.owner).await {
        return r;
    }
    let mut cfg = st.config.read().clone();
    cfg.public.enabled = true;
    cfg.public.mode = PublicMode::Quick;
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    start_tunnel(&st).await;
    Json(view(&st)).into_response()
}

/// `POST /api/public/start`: turn public access back on with the saved setup.
pub async fn start(State(st): St) -> Response {
    if let Err(r) = ensure_owner(&st, None).await {
        return r;
    }
    let mut cfg = st.config.read().clone();
    if cfg.public.mode == PublicMode::Named && cfg.public.hostname.is_none() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "set up a domain first (or use a quick tunnel)",
        );
    }
    cfg.public.enabled = true;
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    start_tunnel(&st).await;
    Json(view(&st)).into_response()
}

#[derive(Deserialize, Default)]
pub struct StopBody {
    /// Also delete the Cloudflare DNS record and tunnel.
    #[serde(default)]
    teardown: bool,
}

/// `POST /api/public/stop`: public host names stop working immediately.
pub async fn stop(State(st): St, body: Option<Json<StopBody>>) -> Response {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    let mut cfg = st.config.read().clone();
    cfg.public.enabled = false;
    cfg.view_hosts
        .retain(|h| !h.ends_with(".trycloudflare.com"));
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    st.public.stop().await;
    let mut errors = Vec::new();
    if b.teardown {
        match client(&st, None) {
            Ok(c) => errors = teardown_named(&st, &c).await,
            Err(_) => errors.push("no Cloudflare API token stored; delete the tunnel and DNS record in the Cloudflare dashboard".into()),
        }
    }
    let mut v = serde_json::to_value(view(&st)).unwrap_or_default();
    v["teardown_errors"] = json!(errors);
    Json(v).into_response()
}

#[derive(Deserialize)]
pub struct PublicPatch {
    allow_owner_key: Option<bool>,
}

/// `PATCH /api/public {allow_owner_key}`
pub async fn patch(State(st): St, Json(b): Json<PublicPatch>) -> Response {
    let mut cfg = st.config.read().clone();
    if let Some(v) = b.allow_owner_key {
        cfg.public.allow_owner_key = v;
    }
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    Json(view(&st)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_trycloudflare_url() {
        assert_eq!(
            trycloudflare_url("INF |  https://seasonal-quiet-lamp-river.trycloudflare.com   |")
                .as_deref(),
            Some("https://seasonal-quiet-lamp-river.trycloudflare.com")
        );
        assert_eq!(
            trycloudflare_url("see https://api.trycloudflare.com/tunnel"),
            None
        );
        assert_eq!(trycloudflare_url("https://example.com"), None);
    }

    #[test]
    fn path_lookup_misses_unknown_tools() {
        assert!(find_on_path("definitely-not-a-9aihub-tool").is_none());
    }
}
