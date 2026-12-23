//! Signed model & price catalog: download, cache, apply (ADR-013).
//!
//! The pure parts (signature, schema, overlay) live in `hub_registry::catalog`. This module
//! does the I/O: a bounded, HTTPS-only conditional GET, the cache in `<data_dir>/catalog/`,
//! the daily background check and the `/api/catalog` handlers.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_registry::catalog::{
    self as cat, Catalog, CatalogError, OverlayReport, PublicKey, DEFAULT_CATALOG_URL,
    MAX_CATALOG_BYTES, MAX_SIGNATURE_BYTES,
};
use hub_registry::Registry;
use hub_store::catalog::url_allowed;
use hub_store::{CatalogConfig, Paths};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::state::AppState;
use crate::util::{self, api_error};

type St = State<Arc<AppState>>;

const CATALOG_FILE: &str = "catalog.json";
const SIG_FILE: &str = "catalog.json.sig";
const STATE_FILE: &str = "state.json";
/// Check at most this often when the last check succeeded.
pub const CHECK_INTERVAL_MS: i64 = 24 * 3600 * 1000;
/// Retry after a failed check.
pub const RETRY_INTERVAL_MS: i64 = 3600 * 1000;
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// What is remembered between runs (`<data_dir>/catalog/state.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Persisted {
    /// URL the validators below belong to (a changed URL drops them).
    pub url: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// When the cached catalog was downloaded.
    pub fetched_at_ms: Option<i64>,
    /// Last check, successful or not.
    pub last_checked_ms: Option<i64>,
    pub last_error: Option<String>,
    /// Signature result of the last download (`None` = none yet / not reached).
    pub signature_ok: Option<bool>,
}

/// In-memory catalog state of a running hub.
#[derive(Default)]
pub struct CatalogRuntime {
    /// Verified cached catalog (may be older than the built-ins; see [`applies`]).
    current: RwLock<Option<Arc<Catalog>>>,
    persisted: RwLock<Persisted>,
    report: RwLock<Option<OverlayReport>>,
    /// Serialises refreshes.
    lock: tokio::sync::Mutex<()>,
}

/// `GET /api/catalog`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogStatus {
    /// `auto_update` as in effect (config + environment).
    pub auto_update: bool,
    /// `NINEAIHUB_CATALOG_AUTO_UPDATE` pins `auto_update` (cannot be changed in the UI).
    pub auto_update_locked: bool,
    /// A public key is configured: remote updates are possible at all.
    pub key_configured: bool,
    pub url: String,
    /// `builtin` (data compiled into this binary) or `remote` (a signed download).
    pub source: String,
    /// Active catalog version (its sequence). Built-in → the binary's sequence.
    pub version: u64,
    pub builtin_version: u64,
    pub generated_at: Option<String>,
    pub source_commit: Option<String>,
    pub fetched_at_ms: Option<i64>,
    pub last_checked_ms: Option<i64>,
    pub next_check_ms: Option<i64>,
    pub last_error: Option<String>,
    pub signature_ok: Option<bool>,
    pub providers_updated: usize,
    pub providers_added: usize,
    /// Catalog entries this build could not use.
    pub skipped: Vec<String>,
}

fn cache_dir(paths: &Paths) -> PathBuf {
    paths.data_dir.join("catalog")
}

fn effective_url(cfg: &CatalogConfig) -> String {
    cfg.url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .unwrap_or(DEFAULT_CATALOG_URL)
        .to_string()
}

fn sig_url(url: &str) -> String {
    format!("{url}.sig")
}

/// The configured key; an invalid override is reported as an error string.
fn public_key(cfg: &CatalogConfig) -> Result<Option<PublicKey>, String> {
    PublicKey::configured(cfg.public_key.as_deref()).map_err(|e| e.to_string())
}

/// Whether `c` should be overlaid on this binary's built-ins.
pub fn applies(c: &Catalog) -> bool {
    c.sequence > cat::builtin_sequence()
}

fn read_bounded(path: &Path, max: usize) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > max as u64 {
        return None;
    }
    std::fs::read(path).ok()
}

/// Read the persisted state (missing or broken = default).
pub fn load_persisted(paths: &Paths) -> Persisted {
    read_bounded(&cache_dir(paths).join(STATE_FILE), 64 * 1024)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_persisted(paths: &Paths, p: &Persisted) {
    let dir = cache_dir(paths);
    let res = std::fs::create_dir_all(&dir).and_then(|()| {
        let text = serde_json::to_vec_pretty(p).map_err(std::io::Error::other)?;
        atomic_write(&dir.join(STATE_FILE), &text)
    });
    if let Err(e) = res {
        tracing::warn!(error = %e, "catalog: cannot save state");
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// The cached catalog, re-verified with the configured key. `None` when there is no key,
/// no cache, or the cache does not verify (it is then ignored, not deleted).
pub fn load_cached(paths: &Paths, cfg: &CatalogConfig) -> Option<Catalog> {
    let key = public_key(cfg).ok().flatten()?;
    let dir = cache_dir(paths);
    let bytes = read_bounded(&dir.join(CATALOG_FILE), MAX_CATALOG_BYTES)?;
    let sig = read_bounded(&dir.join(SIG_FILE), MAX_SIGNATURE_BYTES)?;
    match cat::verify(&bytes, &sig, &key) {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!(error = %e, "catalog: ignoring the cached catalog");
            None
        }
    }
}

/// Built-ins + `catalog` (when newer than the built-ins) + user provider files.
/// A broken user file falls back to built-ins + catalog, like before ADR-013.
pub fn build_registry(
    paths: &Paths,
    catalog: Option<&Catalog>,
) -> (Registry, Option<OverlayReport>) {
    let catalog = catalog.filter(|c| applies(c));
    match Registry::with_catalog_and_overrides(&paths.providers_dir, catalog) {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "invalid provider override file; using built-in providers only");
            let mut reg = Registry::builtin();
            let rep = catalog.map(|c| reg.apply_catalog(c));
            (reg, rep)
        }
    }
}

/// Registry for commands that run without a hub (CLI `providers`, `doctor`).
pub fn registry_for(paths: &Paths, cfg: &CatalogConfig) -> Registry {
    let cached = load_cached(paths, cfg);
    build_registry(paths, cached.as_ref()).0
}

/// Outcome of a successful check.
#[derive(Debug, PartialEq)]
pub enum Fetched {
    /// 304, or the same sequence as the cached catalog.
    Unchanged,
    /// A newer verified catalog, already written to the cache.
    Updated(Box<Catalog>),
}

fn client(url: &str) -> Result<reqwest::Client, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 {
            attempt.error("too many redirects")
        } else if url_allowed(attempt.url().as_str()) {
            attempt.follow()
        } else {
            attempt.error("redirect to a non-HTTPS URL")
        }
    });
    let mut b = reqwest::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .redirect(policy)
        .user_agent(format!("9aihub/{}", env!("CARGO_PKG_VERSION")));
    if !url.starts_with("https://") {
        // Only loopback http:// URLs get this far: never send them through a proxy.
        b = b.no_proxy();
    }
    b.build().map_err(|e| e.to_string())
}

/// Read at most `max` bytes of `resp`'s body; larger bodies are an error.
async fn read_limited(mut resp: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    if resp.content_length().is_some_and(|n| n > max as u64) {
        return Err(format!("response is larger than {max} bytes"));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("download: {e}"))? {
        if out.len() + chunk.len() > max {
            return Err(format!("response is larger than {max} bytes"));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn header(resp: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.len() <= 256)
        .map(str::to_string)
}

/// Check the catalog once: conditional GET, bounded download, verify, rollback check, write
/// the cache. Updates `p` (validators, times, error). Errors leave the cache untouched.
pub async fn check(
    paths: &Paths,
    cfg: &CatalogConfig,
    current: Option<&Catalog>,
    p: &mut Persisted,
) -> Result<Fetched, String> {
    let res = check_inner(paths, cfg, current, p).await;
    p.last_checked_ms = Some(util::now_ms());
    match &res {
        Ok(_) => p.last_error = None,
        Err(e) => {
            tracing::warn!(error = %e, "catalog: update check failed; keeping the current catalog");
            p.last_error = Some(e.clone());
        }
    }
    save_persisted(paths, p);
    res
}

async fn check_inner(
    paths: &Paths,
    cfg: &CatalogConfig,
    current: Option<&Catalog>,
    p: &mut Persisted,
) -> Result<Fetched, String> {
    let key = public_key(cfg)?.ok_or_else(|| {
        "catalog updates are disabled in this build (no signing key yet); see docs/catalog.md"
            .to_string()
    })?;
    let url = effective_url(cfg);
    if !url_allowed(&url) {
        return Err(format!("catalog url '{url}' must be https://"));
    }
    if p.url.as_deref() != Some(url.as_str()) {
        p.etag = None;
        p.last_modified = None;
        p.url = Some(url.clone());
    }
    let http = client(&url)?;
    let mut req = http.get(&url);
    // Validators only help when the catalog they describe is still in the cache.
    if current.is_some() {
        if let Some(e) = &p.etag {
            req = req.header(reqwest::header::IF_NONE_MATCH, e);
        }
        if let Some(m) = &p.last_modified {
            req = req.header(reqwest::header::IF_MODIFIED_SINCE, m);
        }
    }
    let resp = req.send().await.map_err(|e| format!("download: {e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_MODIFIED && current.is_some() {
        return Ok(Fetched::Unchanged);
    }
    if !resp.status().is_success() {
        return Err(format!("download: HTTP {}", resp.status().as_u16()));
    }
    let etag = header(&resp, reqwest::header::ETAG);
    let last_modified = header(&resp, reqwest::header::LAST_MODIFIED);
    let bytes = read_limited(resp, MAX_CATALOG_BYTES).await?;
    let sresp = http
        .get(sig_url(&url))
        .send()
        .await
        .map_err(|e| format!("signature download: {e}"))?;
    if !sresp.status().is_success() {
        return Err(format!(
            "signature download: HTTP {}",
            sresp.status().as_u16()
        ));
    }
    let sig = read_limited(sresp, MAX_SIGNATURE_BYTES).await?;
    let catalog = match cat::verify(&bytes, &sig, &key) {
        Ok(c) => {
            p.signature_ok = Some(true);
            c
        }
        Err(e) => {
            if matches!(
                e,
                CatalogError::BadSignature | CatalogError::BadSignatureFormat(_)
            ) {
                p.signature_ok = Some(false);
            }
            return Err(e.to_string());
        }
    };
    cat::check_sequence(catalog.sequence, current.map(|c| c.sequence))
        .map_err(|e| e.to_string())?;
    p.etag = etag;
    p.last_modified = last_modified;
    if current.is_some_and(|c| c.sequence == catalog.sequence) {
        return Ok(Fetched::Unchanged);
    }
    let dir = cache_dir(paths);
    std::fs::create_dir_all(&dir)
        .and_then(|()| atomic_write(&dir.join(SIG_FILE), &sig))
        .and_then(|()| atomic_write(&dir.join(CATALOG_FILE), &bytes))
        .map_err(|e| format!("cannot write the catalog cache: {e}"))?;
    p.fetched_at_ms = Some(util::now_ms());
    tracing::info!(
        sequence = catalog.sequence,
        providers = catalog.providers.len(),
        "catalog: downloaded a new signed catalog"
    );
    Ok(Fetched::Updated(Box::new(catalog)))
}

fn status_of(
    cfg: &CatalogConfig,
    current: Option<&Catalog>,
    p: &Persisted,
    report: Option<&OverlayReport>,
) -> CatalogStatus {
    let key = public_key(cfg);
    let key_configured = matches!(key, Ok(Some(_)));
    let active = current.filter(|c| applies(c));
    let auto_update = cfg.auto_update_effective();
    let next_check_ms = (auto_update && key_configured).then(|| {
        let wait = if p.last_error.is_some() {
            RETRY_INTERVAL_MS
        } else {
            CHECK_INTERVAL_MS
        };
        p.last_checked_ms.map_or(util::now_ms(), |t| t + wait)
    });
    let last_error = match key {
        Err(e) => Some(format!("catalog.public_key: {e}")),
        Ok(_) => p.last_error.clone(),
    };
    CatalogStatus {
        auto_update,
        auto_update_locked: CatalogConfig::auto_update_from_env(),
        key_configured,
        url: effective_url(cfg),
        source: if active.is_some() {
            "remote"
        } else {
            "builtin"
        }
        .into(),
        version: active.map_or(cat::builtin_sequence(), |c| c.sequence),
        builtin_version: cat::builtin_sequence(),
        generated_at: active.map(|c| c.generated_at.clone()),
        source_commit: active.and_then(|c| c.source_commit.clone()),
        fetched_at_ms: active.and(p.fetched_at_ms),
        last_checked_ms: p.last_checked_ms,
        next_check_ms,
        last_error,
        signature_ok: if active.is_some() {
            Some(true)
        } else {
            p.signature_ok
        },
        providers_updated: active.and(report).map_or(0, |r| r.updated),
        providers_added: active.and(report).map_or(0, |r| r.added),
        skipped: active
            .map(|c| {
                c.skipped
                    .iter()
                    .cloned()
                    .chain(report.map(|r| r.ignored.clone()).unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Status without a running hub (CLI).
pub fn offline_status(paths: &Paths, cfg: &CatalogConfig) -> CatalogStatus {
    let cached = load_cached(paths, cfg);
    let (_, rep) = build_registry(paths, cached.as_ref());
    status_of(cfg, cached.as_ref(), &load_persisted(paths), rep.as_ref())
}

/// `9aihub catalog update` without a running hub: check now and update the cache.
pub async fn offline_update(paths: &Paths, cfg: &CatalogConfig) -> Result<CatalogStatus, String> {
    let cached = load_cached(paths, cfg);
    let mut p = load_persisted(paths);
    let res = check(paths, cfg, cached.as_ref(), &mut p).await?;
    let current = match res {
        Fetched::Updated(c) => Some(*c),
        Fetched::Unchanged => cached,
    };
    let (_, rep) = build_registry(paths, current.as_ref());
    Ok(status_of(cfg, current.as_ref(), &p, rep.as_ref()))
}

impl CatalogRuntime {
    /// Start state: the persisted check state and the cached catalog from [`load_cached`].
    pub fn init(&self, paths: &Paths, cached: Option<Catalog>, report: Option<OverlayReport>) {
        *self.persisted.write() = load_persisted(paths);
        *self.report.write() = report;
        let c = cached.map(Arc::new);
        if let Some(c) = &c {
            if applies(c) {
                tracing::info!(
                    sequence = c.sequence,
                    "catalog: using the cached signed catalog"
                );
            } else {
                tracing::info!(
                    sequence = c.sequence,
                    builtin = cat::builtin_sequence(),
                    "catalog: the cached catalog is not newer than this build; using built-ins"
                );
            }
        }
        *self.current.write() = c;
    }

    pub fn current(&self) -> Option<Arc<Catalog>> {
        self.current.read().clone()
    }

    pub fn set_report(&self, rep: Option<OverlayReport>) {
        *self.report.write() = rep;
    }

    fn due(&self, cfg: &CatalogConfig) -> bool {
        if !cfg.auto_update_effective() || !matches!(public_key(cfg), Ok(Some(_))) {
            return false;
        }
        let p = self.persisted.read();
        let wait = if p.last_error.is_some() {
            RETRY_INTERVAL_MS
        } else {
            CHECK_INTERVAL_MS
        };
        p.last_checked_ms.is_none_or(|t| util::now_ms() - t >= wait)
    }
}

/// Status of a running hub.
pub fn status(st: &AppState) -> CatalogStatus {
    let cfg = st.config.read().catalog.clone();
    let rt = &st.catalog;
    let cur = rt.current();
    let p = rt.persisted.read().clone();
    let rep = rt.report.read().clone();
    status_of(&cfg, cur.as_deref(), &p, rep.as_ref())
}

/// Check now and make a newer catalog live.
pub async fn refresh(st: &AppState) -> Result<CatalogStatus, String> {
    let rt = &st.catalog;
    let _guard = rt.lock.lock().await;
    let cfg = st.config.read().catalog.clone();
    let cur = rt.current();
    let mut p = rt.persisted.read().clone();
    let res = check(&st.paths, &cfg, cur.as_deref(), &mut p).await;
    *rt.persisted.write() = p;
    if let Fetched::Updated(c) = res? {
        *rt.current.write() = Some(Arc::new(*c));
        st.rebuild_registry();
    }
    Ok(status(st))
}

/// Background task: first check shortly after start, then whenever one is due.
pub fn spawn_auto_update(st: Arc<AppState>) {
    tokio::spawn(async move {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(20)) => {}
            _ = st.wait_shutdown() => return,
        }
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = st.wait_shutdown() => return,
            }
            let cfg = st.config.read().catalog.clone();
            if st.catalog.due(&cfg) {
                let _ = refresh(&st).await;
            }
        }
    });
}

// ----------------------------------------------------------------- handlers

pub async fn get(State(st): St) -> Response {
    Json(status(&st)).into_response()
}

pub async fn post_refresh(State(st): St) -> Response {
    let cfg = st.config.read().catalog.clone();
    if !matches!(public_key(&cfg), Ok(Some(_))) {
        return api_error(
            StatusCode::CONFLICT,
            "catalog updates are disabled in this build (no signing key yet); see docs/catalog.md",
        );
    }
    match refresh(&st).await {
        Ok(s) => Json(s).into_response(),
        Err(e) => api_error(StatusCode::BAD_GATEWAY, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogPatch {
    auto_update: bool,
}

/// `PUT /api/catalog {auto_update}`: the owner turns daily checks on or off.
pub async fn put(State(st): St, Json(doc): Json<CatalogPatch>) -> Response {
    if CatalogConfig::auto_update_from_env() {
        return api_error(
            StatusCode::CONFLICT,
            format!(
                "{} is set in the environment; change it there",
                hub_store::CATALOG_AUTO_UPDATE_ENV
            ),
        );
    }
    let mut cfg = st.config.read().clone();
    cfg.catalog.auto_update = doc.auto_update;
    if let Err(e) = st.save_config(cfg) {
        return crate::admin::store_err(e);
    }
    Json(status(&st)).into_response()
}
