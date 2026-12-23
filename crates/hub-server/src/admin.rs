//! Admin API used by the desktop app (`docs/admin-api.md`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_connect::{ConnectError, ConnectOptions, Env, HubEndpoint};
use hub_ir::{ChatRequest, Message};
use hub_registry::{AuthKind, Provider};
use hub_router::{AccountHealth, Outcome, Profile, PROFILE_PREFIX};
use hub_squeeze::SqueezeConfig;
use hub_store::{Account, StoreError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::state::AppState;
use crate::upstream::{self, Target};
use crate::util::{self, api_error};

type St = State<Arc<AppState>>;

pub(crate) fn store_err(e: StoreError) -> Response {
    match e {
        StoreError::NotFound(m) => api_error(StatusCode::NOT_FOUND, format!("not found: {m}")),
        other => {
            tracing::error!(error = %other, "store error");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, other.to_string())
        }
    }
}

pub async fn health() -> Response {
    Json(json!({
        "status": "ok",
        "service": crate::HEALTH_SERVICE,
        "version": env!("CARGO_PKG_VERSION"),
    }))
    .into_response()
}

pub async fn api_not_found(uri: axum::http::Uri) -> Response {
    api_error(
        StatusCode::NOT_FOUND,
        format!("no such endpoint: {}", uri.path()),
    )
}

// ------------------------------------------------------------------ status

#[derive(Serialize)]
pub struct StatusView {
    version: &'static str,
    host: String,
    port: u16,
    base_url: String,
    uptime_s: u64,
    default_profile: String,
    squeeze_enabled: bool,
    secrets_backend: &'static str,
    /// Server mode (ADR-010): the dashboard shows a badge and hides local-only features.
    server_mode: bool,
    /// Public URL in server mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    public_url: Option<String>,
    /// The proxy key AI tools use on `/v1/*` (shown on the Connect screen; the
    /// admin API is loopback + admin-token only, so this does not widen access).
    api_key: String,
}

pub async fn status(State(st): St) -> Response {
    let server = st.server_mode();
    let cfg = st.config.read();
    Json(StatusView {
        version: env!("CARGO_PKG_VERSION"),
        host: st.addr.ip().to_string(),
        port: st.addr.port(),
        base_url: server
            .as_ref()
            .map(|m| m.public_url.clone())
            .unwrap_or_else(|| format!("http://{}", st.addr)),
        server_mode: server.is_some(),
        public_url: server.as_ref().map(|m| m.public_url.clone()),
        uptime_s: st.started_at.elapsed().as_secs(),
        default_profile: cfg.router.default_profile.clone(),
        squeeze_enabled: cfg.squeeze.enabled,
        secrets_backend: st.secrets.backend(),
        api_key: cfg.api_key.clone(),
    })
    .into_response()
}

// ------------------------------------------------------------------- stats

// `/api/stats` lives in `usage.rs`.

#[derive(Deserialize)]
pub struct LimitQuery {
    limit: Option<usize>,
    /// Only requests made with this hub-issued key (ADR-008).
    #[serde(default)]
    pub(crate) key_id: Option<String>,
}

impl LimitQuery {
    /// Requested row count (default 100, 1..=1000).
    pub(crate) fn limit(&self) -> usize {
        self.limit.unwrap_or(100).clamp(1, 1000)
    }
}

pub async fn requests(State(st): St, Query(q): Query<LimitQuery>) -> Response {
    let limit = q.limit();
    let store = st.store.clone();
    let key = q.key_id.filter(|k| !k.is_empty());
    match tokio::task::spawn_blocking(move || match key {
        Some(k) => store.recent_requests_for_keys(&[k], limit),
        None => store.recent_requests(limit),
    })
    .await
    {
        Ok(Ok(rows)) => Json(rows).into_response(),
        Ok(Err(e)) => store_err(e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// --------------------------------------------------------------- providers

#[derive(Serialize)]
struct AccountView {
    #[serde(flatten)]
    account: Account,
    health: AccountHealth,
}

#[derive(Serialize)]
struct ProviderView<'a> {
    id: &'a str,
    name: &'a str,
    wire: hub_ir::WireFormat,
    base_url: &'a str,
    tier: &'a str,
    key_url: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signup_url: Option<&'a str>,
    docs: Option<&'a str>,
    /// Official free tier (`[free_tier]`), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    free_tier: Option<&'a hub_registry::FreeTier>,
    /// Why `hub/free` skips this provider (server mode, ADR-014).
    #[serde(skip_serializing_if = "Option::is_none")]
    free_profile_excluded: Option<String>,
    auth_kind: &'static str,
    open_catalog: bool,
    /// Created from the app (`POST /api/custom-providers`); deletable.
    custom: bool,
    models: &'a [hub_registry::ModelInfo],
    accounts: Vec<AccountView>,
}

fn auth_kind(a: &AuthKind) -> &'static str {
    match a {
        AuthKind::Bearer => "bearer",
        AuthKind::Header { .. } => "header",
        AuthKind::None => "none",
    }
}

fn default_health(a: &Account) -> AccountHealth {
    AccountHealth {
        account_id: a.id.clone(),
        provider: a.provider.clone(),
        state: if a.enabled { "ok" } else { "disabled" }.into(),
        cooldown_ms: 0,
        last_error: None,
        latency_ms_ewma: None,
        successes: 0,
        failures: 0,
        quota_used_pct: None,
        quota_reset_ms: None,
        quota_source: None,
    }
}

const TIER_ORDER: &[&str] = &["subscription", "paid", "cheap", "free", "local", "custom"];

pub async fn providers(State(st): St) -> Response {
    provider_list(&st, false)
}

/// The provider list. `viewer` (the read-only `/view/api/providers`) drops
/// every base URL and upstream error text, keeping names, tiers and health.
pub(crate) fn provider_list(st: &AppState, viewer: bool) -> Response {
    let health: HashMap<String, AccountHealth> = st
        .router
        .health_snapshot(Instant::now())
        .into_iter()
        .map(|h| (h.account_id.clone(), h))
        .collect();
    let accounts = st.accounts();
    let registry = st.registry();
    // CLI bridges have their own API (`/api/bridges`) and UI section.
    let mut provs: Vec<&Provider> = registry.providers().filter(|p| !p.is_bridge()).collect();
    provs.sort_by_key(|p| {
        (
            TIER_ORDER
                .iter()
                .position(|t| *t == p.tier)
                .unwrap_or(TIER_ORDER.len()),
            p.id.clone(),
        )
    });
    let out: Vec<ProviderView<'_>> = provs
        .into_iter()
        .map(|p| ProviderView {
            id: &p.id,
            name: &p.name,
            wire: p.wire,
            base_url: if viewer { "" } else { &p.base_url },
            tier: &p.tier,
            key_url: p.key_url.as_deref(),
            signup_url: p.signup_url.as_deref(),
            docs: p.docs.as_deref(),
            free_tier: p.free_tier.as_ref(),
            free_profile_excluded: st.router.free_exclusion(&p.id),
            auth_kind: auth_kind(&p.auth),
            open_catalog: p.open_catalog,
            custom: crate::custom::is_custom_id(&p.id),
            models: &p.models,
            accounts: accounts
                .iter()
                .filter(|a| a.provider == p.id)
                .map(|a| {
                    let mut view = AccountView {
                        health: health
                            .get(&a.id)
                            .cloned()
                            .unwrap_or_else(|| default_health(a)),
                        account: a.clone(),
                    };
                    if viewer {
                        view.account.base_url = None;
                        view.health.last_error = None;
                    }
                    view
                })
                .collect(),
        })
        // The viewer only sees providers that have accounts.
        .filter(|v| !viewer || !v.accounts.is_empty())
        .collect();
    Json(out).into_response()
}

#[derive(Deserialize)]
pub struct NewAccount {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
}

fn clean_base_url(s: Option<String>) -> Result<Option<String>, Response> {
    let Some(s) = s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    match reqwest::Url::parse(&s) {
        Ok(u) if (u.scheme() == "http" || u.scheme() == "https") && u.host_str().is_some() => {
            Ok(Some(s.trim_end_matches('/').to_string()))
        }
        _ => Err(api_error(
            StatusCode::BAD_REQUEST,
            "base_url must be an http:// or https:// URL",
        )),
    }
}

/// The URL requests for `acc` go to (account override or provider default).
fn effective_base_url(st: &AppState, acc: &Account) -> String {
    acc.base_url
        .clone()
        .filter(|b| !b.trim().is_empty())
        .or_else(|| st.registry().get(&acc.provider).map(|p| p.base_url.clone()))
        .unwrap_or_default()
}

/// `scheme://host:port` (default ports filled in); None if unparsable.
fn origin(url: &str) -> Option<String> {
    let u = reqwest::Url::parse(url.trim()).ok()?;
    Some(format!(
        "{}://{}:{}",
        u.scheme(),
        u.host_str()?.to_ascii_lowercase(),
        u.port_or_known_default()?
    ))
}

pub async fn add_account(
    State(st): St,
    Path(provider_id): Path<String>,
    Json(body): Json<NewAccount>,
) -> Response {
    let registry = st.registry();
    let Some(provider) = registry.get(&provider_id) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("unknown provider: {provider_id}"),
        );
    };
    if provider.is_bridge() {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!(
                "{} is a CLI bridge: enable it with `9aihub bridge enable {provider_id}` or \
                 PATCH /api/bridges/{provider_id}",
                provider.name
            ),
        );
    }
    let api_key = body
        .api_key
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty());
    match create_account(&st, provider, body.label, api_key, body.base_url) {
        Ok(acc) => (StatusCode::CREATED, Json(acc)).into_response(),
        Err(r) => r,
    }
}

/// Validate and store a new account (secret first, then the row) and make it live.
pub(crate) fn create_account(
    st: &AppState,
    provider: &Provider,
    label: Option<String>,
    api_key: Option<String>,
    base_url: Option<String>,
) -> Result<Account, Response> {
    if provider.auth != AuthKind::None && api_key.is_none() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            format!("api_key is required for {}", provider.name),
        ));
    }
    let base_url = clean_base_url(base_url)?;
    let existing = st
        .accounts()
        .iter()
        .filter(|a| a.provider == provider.id)
        .count();
    let label = label
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| {
            if existing == 0 {
                provider.name.clone()
            } else {
                format!("{} #{}", provider.name, existing + 1)
            }
        });
    let acc = Account {
        id: util::new_account_id(),
        provider: provider.id.clone(),
        label,
        enabled: true,
        base_url,
        created_at_ms: util::now_ms(),
    };
    if let Some(k) = &api_key {
        st.secrets.set(&acc.id, k).map_err(store_err)?;
    }
    if let Err(e) = st.store.insert_account(&acc) {
        let _ = st.secrets.delete(&acc.id);
        return Err(store_err(e));
    }
    st.forget_secret(&acc.id);
    st.reload_accounts();
    tracing::info!(provider = %acc.provider, account = %acc.id, "account added");
    Ok(acc)
}

#[derive(Deserialize)]
pub struct AccountPatch {
    label: Option<String>,
    enabled: Option<bool>,
    base_url: Option<String>,
    api_key: Option<String>,
}

pub async fn patch_account(
    State(st): St,
    Path(id): Path<String>,
    Json(body): Json<AccountPatch>,
) -> Response {
    let mut acc = match st.store.get_account(&id) {
        Ok(a) => a,
        Err(e) => return store_err(e),
    };
    if let Some(l) = body.label {
        let l = l.trim().to_string();
        if l.is_empty() {
            return api_error(StatusCode::BAD_REQUEST, "label must not be empty");
        }
        acc.label = l;
    }
    if let Some(e) = body.enabled {
        acc.enabled = e;
    }
    let new_key = body
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    if let Some(b) = body.base_url {
        let old_origin = origin(&effective_base_url(&st, &acc));
        acc.base_url = match clean_base_url(Some(b)) {
            Ok(b) => b,
            Err(r) => return r,
        };
        // A stored key is bound to the origin it was entered for: moving the
        // account elsewhere must not silently send that key to the new host.
        if origin(&effective_base_url(&st, &acc)) != old_origin
            && new_key.is_none()
            && st.secret(&acc.id).is_some()
        {
            return api_error(
                StatusCode::BAD_REQUEST,
                "re-enter the API key when changing the base URL",
            );
        }
    }
    if let Some(k) = body.api_key.map(|k| k.trim().to_string()) {
        if k.is_empty() {
            return api_error(StatusCode::BAD_REQUEST, "api_key must not be empty");
        }
        if let Err(e) = st.secrets.set(&acc.id, &k) {
            return store_err(e);
        }
        st.forget_secret(&acc.id);
    }
    if let Err(e) = st.store.update_account(&acc) {
        return store_err(e);
    }
    st.reload_accounts();
    Json(acc).into_response()
}

pub async fn delete_account(State(st): St, Path(id): Path<String>) -> Response {
    if let Err(e) = st.store.delete_account(&id) {
        return store_err(e);
    }
    if let Err(e) = st.secrets.delete(&id) {
        tracing::warn!(account = %id, error = %e, "could not delete secret");
    }
    st.forget_secret(&id);
    st.reload_accounts();
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize, Default)]
pub struct TestBody {
    #[serde(default)]
    model: Option<String>,
}

#[derive(Serialize)]
struct TestResult {
    ok: bool,
    latency_ms: u64,
    model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Cheapest listed model (input + output price), else the first.
fn cheapest_model(p: &Provider) -> Option<String> {
    p.models
        .iter()
        .min_by(|a, b| {
            (a.input_per_mtok + a.output_per_mtok)
                .partial_cmp(&(b.input_per_mtok + b.output_per_mtok))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|m| m.id.clone())
}

/// For Ollama, prefer a model that is actually pulled.
async fn ollama_local_model(st: &AppState, base: &str) -> Option<String> {
    let url = format!(
        "{}/api/tags",
        base.trim_end_matches('/').trim_end_matches("/v1")
    );
    let resp = st
        .client_for(&url)
        .get(&url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    let v: Value = resp.json().await.ok()?;
    v.get("models")?
        .as_array()?
        .first()?
        .get("name")?
        .as_str()
        .map(str::to_string)
}

pub async fn test_account(
    State(st): St,
    Path(id): Path<String>,
    body: Option<Json<TestBody>>,
) -> Response {
    let body = body.map(|b| b.0).unwrap_or_default();
    let acc = match st.store.get_account(&id) {
        Ok(a) => a,
        Err(e) => return store_err(e),
    };
    let registry = st.registry();
    let Some(provider) = registry.get(&acc.provider) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("unknown provider: {}", acc.provider),
        );
    };
    let secret = st.secret(&acc.id);
    let target = Target {
        provider,
        account: &acc,
        secret: secret.as_deref(),
    };
    let base = target.base_url();
    let requested = body
        .model
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .map(|m| {
            m.strip_prefix(&format!("{}/", provider.id))
                .map(str::to_string)
                .unwrap_or(m)
        });
    let model = match requested {
        Some(m) => m,
        None => {
            let local = if provider.id == "ollama" {
                ollama_local_model(&st, &base).await
            } else {
                None
            };
            match local.or_else(|| cheapest_model(provider)) {
                Some(m) => m,
                None => {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        "provider lists no models; pass {\"model\": \"...\"}",
                    )
                }
            }
        }
    };
    let model = provider
        .model(&model)
        .map(|m| m.id.clone())
        .unwrap_or(model);
    let result = |ok: bool, latency_ms: u64, error: Option<String>| {
        Json(TestResult {
            ok,
            latency_ms,
            model: format!("{}/{}", provider.id, model),
            error,
        })
        .into_response()
    };
    if provider.auth != AuthKind::None && secret.is_none() {
        return result(false, 0, Some("no API key stored for this account".into()));
    }
    let req = ChatRequest {
        model: model.clone(),
        messages: vec![Message::user_text("Reply with OK")],
        max_tokens: Some(8),
        ..Default::default()
    };
    let payload = match hub_translate::encode_request(provider.wire, &req, &model) {
        Ok(p) => p,
        Err(e) => return result(false, 0, Some(e.to_string())),
    };
    let url = upstream::endpoint(provider, &base, &model, false);
    let client = st.client_for(&url);
    let started = Instant::now();
    let sent = upstream::build(
        client,
        &target,
        &url,
        &payload,
        false,
        provider.wire,
        &axum::http::HeaderMap::new(),
    )
    .timeout(Duration::from_secs(30))
    .send()
    .await;
    let latency = started.elapsed().as_millis() as u64;
    let resp = match sent {
        Ok(r) => r,
        Err(e) => return result(false, latency, Some(format!("cannot reach {base}: {e}"))),
    };
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let raw = upstream::read_capped(resp, upstream::ERROR_BODY_CAP).await;
        return result(
            false,
            latency,
            Some(format!("HTTP {status}: {}", upstream::error_message(&raw))),
        );
    }
    let decoded = match resp.json::<Value>().await {
        Ok(v) => hub_translate::decode_response(provider.wire, &v).map_err(|e| e.to_string()),
        Err(e) => Err(format!("invalid JSON: {e}")),
    };
    match decoded {
        Ok(_) => {
            st.router.report(
                &hub_router::Attempt {
                    provider: provider.id.clone(),
                    model: model.clone(),
                    account_id: acc.id.clone(),
                    profile: None,
                    tier: None,
                    reason: "test".into(),
                },
                &Outcome::Success {
                    latency_ms: latency,
                },
                Instant::now(),
            );
            result(true, latency, None)
        }
        Err(e) => result(false, latency, Some(e)),
    }
}

// ---------------------------------------------------------------- profiles

#[derive(Serialize, Deserialize)]
pub struct ProfilesDoc {
    default_profile: String,
    profiles: Vec<Profile>,
}

pub async fn get_profiles(State(st): St) -> Response {
    let cfg = st.router_config();
    Json(ProfilesDoc {
        default_profile: cfg.default_profile,
        profiles: cfg.profiles,
    })
    .into_response()
}

fn valid_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn validate_target(st: &AppState, target: &str) -> Result<(), String> {
    let Some((prov, model)) = target.split_once('/') else {
        return Err(format!("target '{target}' must be 'provider/model'"));
    };
    if model.trim().is_empty() {
        return Err(format!("target '{target}' has no model"));
    }
    let registry = st.registry();
    let Some(p) = registry.get(prov) else {
        return Err(format!("target '{target}': unknown provider '{prov}'"));
    };
    if p.model(model).is_none() && !p.open_catalog {
        return Err(format!(
            "target '{target}': model '{model}' is not in the {} catalog",
            p.name
        ));
    }
    Ok(())
}

fn validate_profiles(st: &AppState, doc: &mut ProfilesDoc) -> Result<(), String> {
    if doc.profiles.is_empty() {
        return Err("at least one profile is required".into());
    }
    let mut ids = HashSet::new();
    for p in doc.profiles.iter_mut() {
        p.id = p.id.trim().to_string();
        if let Some(rest) = p.id.strip_prefix(PROFILE_PREFIX) {
            p.id = rest.to_string();
        }
        if !valid_profile_id(&p.id) {
            return Err(format!(
                "profile id '{}' must be non-empty and use letters, digits, '-', '_' or '.'",
                p.id
            ));
        }
        if !ids.insert(p.id.to_ascii_lowercase()) {
            return Err(format!("duplicate profile id '{}'", p.id));
        }
        if hub_router::find_combo(&st.router_config().combos, &p.id).is_some() {
            return Err(format!("profile id '{}' clashes with a combo", p.id));
        }
        if p.tiers.is_empty() {
            return Err(format!("profile '{}' has no tiers", p.id));
        }
        let mut tier_names = HashSet::new();
        for t in p.tiers.iter_mut() {
            t.name = t.name.trim().to_string();
            if t.name.is_empty() {
                return Err(format!("profile '{}' has a tier without a name", p.id));
            }
            if !tier_names.insert(t.name.clone()) {
                return Err(format!("profile '{}': duplicate tier '{}'", p.id, t.name));
            }
            if t.targets.is_empty() {
                return Err(format!(
                    "profile '{}' tier '{}' has no targets",
                    p.id, t.name
                ));
            }
            for target in t.targets.iter_mut() {
                *target = target.trim().to_string();
                validate_target(st, target)
                    .map_err(|e| format!("profile '{}' tier '{}': {e}", p.id, t.name))?;
            }
            if let Some(b) = t.daily_budget_usd {
                if !b.is_finite() || b < 0.0 {
                    return Err(format!(
                        "profile '{}' tier '{}': daily_budget_usd must be >= 0",
                        p.id, t.name
                    ));
                }
            }
        }
    }
    let def = doc.default_profile.trim();
    let def = def.strip_prefix(PROFILE_PREFIX).unwrap_or(def).to_string();
    if !doc.profiles.iter().any(|p| p.id == def) {
        return Err(format!(
            "default_profile '{def}' is not one of the profiles"
        ));
    }
    doc.default_profile = def;
    Ok(())
}

pub async fn put_profiles(State(st): St, Json(mut doc): Json<ProfilesDoc>) -> Response {
    if let Err(e) = validate_profiles(&st, &mut doc) {
        return api_error(StatusCode::BAD_REQUEST, e);
    }
    let mut cfg = st.config.read().clone();
    // model_map entries pointing at removed profiles would break routing.
    for (pat, target) in &cfg.router.model_map {
        if let Some(p) = target.strip_prefix(PROFILE_PREFIX) {
            if !doc.profiles.iter().any(|x| x.id.eq_ignore_ascii_case(p)) {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!("model_map '{pat}' points to {target}, which would no longer exist"),
                );
            }
        }
    }
    cfg.router.profiles = doc.profiles;
    cfg.router.default_profile = doc.default_profile;
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    get_profiles(State(st)).await
}

// ---------------------------------------------------------------- settings

#[derive(Serialize, Deserialize)]
pub struct SettingsDoc {
    squeeze: SqueezeConfig,
    retention_days: u32,
    #[serde(default)]
    model_map: BTreeMap<String, String>,
}

pub async fn get_settings(State(st): St) -> Response {
    let cfg = st.config.read();
    Json(SettingsDoc {
        squeeze: cfg.squeeze.clone(),
        retention_days: cfg.retention_days,
        model_map: cfg.router.model_map.clone(),
    })
    .into_response()
}

pub async fn put_settings(State(st): St, Json(mut doc): Json<SettingsDoc>) -> Response {
    if !(1..=3650).contains(&doc.retention_days) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "retention_days must be between 1 and 3650",
        );
    }
    if doc.squeeze.max_chars == 0 || doc.squeeze.min_chars > doc.squeeze.max_chars {
        return api_error(
            StatusCode::BAD_REQUEST,
            "squeeze: need 0 < max_chars and min_chars <= max_chars",
        );
    }
    doc.squeeze.exempt_tools = doc
        .squeeze
        .exempt_tools
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    let mut cfg = st.config.read().clone();
    let mut map = BTreeMap::new();
    for (pat, target) in doc.model_map {
        let (pat, target) = (pat.trim().to_string(), target.trim().to_string());
        if pat.is_empty() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "model_map pattern must not be empty",
            );
        }
        if let Some(p) = target.strip_prefix(PROFILE_PREFIX) {
            if !cfg
                .router
                .profiles
                .iter()
                .any(|x| x.id.eq_ignore_ascii_case(p))
            {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    format!("model_map '{pat}': unknown profile {target}"),
                );
            }
        } else if hub_router::find_combo(&cfg.router.combos, &target).is_some() {
            // A combo name (ADR-012).
        } else if let Err(e) = validate_target(&st, &target) {
            return api_error(StatusCode::BAD_REQUEST, format!("model_map '{pat}': {e}"));
        }
        map.insert(pat, target);
    }
    let retention_changed = cfg.retention_days != doc.retention_days;
    cfg.squeeze = doc.squeeze;
    cfg.retention_days = doc.retention_days;
    cfg.router.model_map = map;
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    if retention_changed {
        st.prune_logs();
    }
    get_settings(State(st)).await
}

// ----------------------------------------------------------------- clients

fn hub_endpoint(st: &AppState) -> HubEndpoint {
    let cfg = st.config.read();
    let host = match st.addr.ip() {
        ip if ip.is_unspecified() => "127.0.0.1".to_string(),
        std::net::IpAddr::V6(ip) => format!("[{ip}]"),
        ip => ip.to_string(),
    };
    HubEndpoint {
        base_url: format!("http://{host}:{}", st.addr.port()),
        api_key: cfg.api_key.clone(),
        default_model: format!("{PROFILE_PREFIX}{}", cfg.router.default_profile),
    }
}

pub async fn clients(State(st): St) -> Response {
    let hub = hub_endpoint(&st);
    match tokio::task::spawn_blocking(move || hub_connect::clients(&Env::from_system(), &hub)).await
    {
        Ok(list) => Json(list).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn connect_err(e: ConnectError) -> Response {
    match e {
        ConnectError::UnknownClient(c) => {
            api_error(StatusCode::NOT_FOUND, format!("unknown client: {c}"))
        }
        ConnectError::Invalid(m) => api_error(StatusCode::BAD_REQUEST, m),
        ConnectError::Manual(name, instructions) => api_error(
            StatusCode::CONFLICT,
            format!("{name} must be configured manually:\n{instructions}"),
        ),
        other => api_error(StatusCode::INTERNAL_SERVER_ERROR, other.to_string()),
    }
}

/// `POST /api/clients/{id}/connect` with an optional body
/// `{model_overrides: {slot: model}}` (see `GET /api/clients/{id}`).
pub async fn connect_client(
    State(st): St,
    Path(id): Path<String>,
    body: Option<Json<ConnectOptions>>,
) -> Response {
    let hub = hub_endpoint(&st);
    let opts = body.map(|Json(b)| b).unwrap_or_default();
    match tokio::task::spawn_blocking(move || {
        hub_connect::connect_with(&Env::from_system(), &id, &hub, &opts)
    })
    .await
    {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => connect_err(e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `GET /api/clients/{id}`: `ClientDetails` (info + model slots + mapping).
pub async fn client_details(State(st): St, Path(id): Path<String>) -> Response {
    let hub = hub_endpoint(&st);
    match tokio::task::spawn_blocking(move || {
        hub_connect::client_details(&Env::from_system(), &id, &hub)
    })
    .await
    {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => connect_err(e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// `POST /api/clients/{id}/preview` `{model_overrides?}` -> `{instructions}`:
/// the copy-paste config with that mapping; nothing is written.
pub async fn preview_client(
    State(st): St,
    Path(id): Path<String>,
    body: Option<Json<ConnectOptions>>,
) -> Response {
    let hub = hub_endpoint(&st);
    let opts = body.map(|Json(b)| b).unwrap_or_default();
    match hub_connect::preview_instructions(&id, &hub, &opts) {
        Ok(instructions) => Json(json!({ "instructions": instructions })).into_response(),
        Err(e) => connect_err(e),
    }
}

pub async fn disconnect_client(Path(id): Path<String>) -> Response {
    match tokio::task::spawn_blocking(move || hub_connect::disconnect(&Env::from_system(), &id))
        .await
    {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => connect_err(e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// ------------------------------------------------------------------ models

#[derive(Serialize)]
struct ModelEntry {
    id: String,
    provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    context: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output: Option<u64>,
    input_per_mtok: f64,
    output_per_mtok: f64,
    /// Model capabilities. For `hub/<profile>` entries: the union over the
    /// profile's targets that have an enabled account (the router skips
    /// targets that lack a capability a request needs, e.g. vision).
    caps: Vec<hub_registry::Capability>,
    available: bool,
}

pub async fn models(State(st): St) -> Response {
    model_list(&st, |_| true)
}

/// `ModelEntry` list (as `/api/models`) restricted to ids `keep` accepts.
pub(crate) fn model_list(st: &AppState, keep: impl Fn(&str) -> bool) -> Response {
    let cfg = st.router_config();
    let accounts = st.accounts();
    let registry = st.registry();
    let mut out: Vec<ModelEntry> = Vec::new();
    let groups = cfg
        .profiles
        .iter()
        .map(|p| {
            (
                format!("{PROFILE_PREFIX}{}", p.id),
                "hub",
                p.description.clone(),
                p.tiers
                    .iter()
                    .flat_map(|t| t.targets.iter().cloned())
                    .collect::<Vec<String>>(),
            )
        })
        .chain(cfg.combos.iter().map(|c| {
            (
                c.name.clone(),
                "combo",
                if c.description.is_empty() {
                    format!(
                        "Combo ({}): {} targets",
                        c.strategy.as_str(),
                        c.targets.len()
                    )
                } else {
                    c.description.clone()
                },
                c.targets.iter().map(|t| t.target.clone()).collect(),
            )
        }));
    for (id, kind, description, targets) in groups {
        let mut available = false;
        let mut caps: Vec<hub_registry::Capability> = Vec::new();
        for t in &targets {
            let Some((prov, model)) = t.split_once('/') else {
                continue;
            };
            if !accounts.iter().any(|a| a.enabled && a.provider == prov) {
                continue;
            }
            available = true;
            if let Some(m) = registry.get(prov).and_then(|p| p.model(model)) {
                for c in &m.caps {
                    if !caps.contains(c) {
                        caps.push(*c);
                    }
                }
            }
        }
        out.push(ModelEntry {
            id,
            provider: kind.into(),
            name: (!description.is_empty()).then_some(description),
            context: 0,
            max_output: None,
            input_per_mtok: 0.0,
            output_per_mtok: 0.0,
            caps,
            available,
        });
    }
    for p in registry.providers() {
        let available = accounts.iter().any(|a| a.enabled && a.provider == p.id);
        for m in &p.models {
            out.push(ModelEntry {
                id: format!("{}/{}", p.id, m.id),
                provider: p.id.clone(),
                name: m.name.clone(),
                context: m.context,
                max_output: m.max_output,
                input_per_mtok: m.input_per_mtok,
                output_per_mtok: m.output_per_mtok,
                caps: m.caps.clone(),
                available,
            });
        }
    }
    out.retain(|m| keep(&m.id));
    Json(out).into_response()
}

#[cfg(test)]
mod tests {
    use super::origin;

    #[test]
    fn origins() {
        assert_eq!(
            origin("https://api.anthropic.com"),
            origin("https://API.anthropic.com:443/v1")
        );
        assert_ne!(origin("https://a.test"), origin("http://a.test"));
        assert_ne!(origin("http://127.0.0.1:1"), origin("http://127.0.0.1:2"));
    }
}
