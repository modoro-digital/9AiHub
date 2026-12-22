//! CLI Bridge glue (ADR-009): synthetic accounts, per-bridge concurrency, attempts
//! for the proxy, and the `/api/bridges` admin API.
//!
//! 9AIHub only spawns the user's installed CLI. Nothing here reads, stores or forwards
//! any vendor credential.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_bridge::{
    BridgeError, BridgeSettings, Detection, FailKind, Invocation, Session, SpawnOptions,
    ToolsPolicy, Vendor,
};
use hub_ir::{ChatRequest, ChatResponse, ContentPart, Message, StopReason, StreamEvent, Usage};
use hub_registry::Provider;
use hub_router::{AccountHealth, Attempt, ErrorClass, Outcome};
use hub_store::Account;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::state::AppState;
use crate::util::api_error;

/// Synthetic account id of an enabled bridge (never stored in the account table).
pub fn account_id(provider_id: &str) -> String {
    format!("bridge:{provider_id}")
}

/// Synthetic accounts for every enabled bridge provider.
pub(crate) fn accounts(st: &AppState) -> Vec<Account> {
    // Consumer subscriptions are personal: never offered by a server (ADR-010).
    if st.server_mode().is_some() {
        return Vec::new();
    }
    let cfg = st.config.read();
    st.registry()
        .providers()
        .filter(|p| p.is_bridge() && cfg.bridge(&p.id).enabled)
        .map(|p| Account {
            id: account_id(&p.id),
            provider: p.id.clone(),
            label: "Subscription (CLI)".into(),
            enabled: true,
            base_url: None,
            created_at_ms: 0,
        })
        .collect()
}

/// Per-bridge semaphores, resized when `max_concurrency` changes.
#[derive(Default)]
pub struct Bridges {
    sems: Mutex<HashMap<String, (u32, Arc<Semaphore>)>>,
}

impl Bridges {
    fn sem(&self, id: &str, max: u32) -> Arc<Semaphore> {
        let mut m = self.sems.lock();
        match m.get(id) {
            Some((n, s)) if *n == max => s.clone(),
            // A resize starts a fresh semaphore; runs holding old permits finish normally.
            _ => {
                let s = Arc::new(Semaphore::new(max as usize));
                m.insert(id.to_string(), (max, s.clone()));
                s
            }
        }
    }

    /// A run slot, or None when `max` runs are already in flight.
    pub fn try_acquire(&self, id: &str, max: u32) -> Option<OwnedSemaphorePermit> {
        self.sem(id, max).try_acquire_owned().ok()
    }

    /// Runs in flight for bridge `id`.
    pub fn running(&self, id: &str) -> u32 {
        self.sems
            .lock()
            .get(id)
            .map(|(n, s)| n.saturating_sub(s.available_permits() as u32))
            .unwrap_or(0)
    }
}

pub(crate) fn class_of(k: FailKind) -> ErrorClass {
    match k {
        FailKind::Credential => ErrorClass::Credential,
        FailKind::RateLimit => ErrorClass::RateLimit,
        FailKind::Transient => ErrorClass::Transient,
    }
}

fn vendor_of(p: &Provider) -> Option<(Vendor, &hub_registry::BridgeDef)> {
    let def = p.bridge.as_ref()?;
    Some((Vendor::parse(&def.vendor)?, def))
}

/// The CLI to run: the config-file override, else the registry command on `PATH`.
fn program(def: &hub_registry::BridgeDef, settings: &BridgeSettings) -> Option<PathBuf> {
    let cmd = settings
        .command
        .as_deref()
        .filter(|c| !c.trim().is_empty())
        .unwrap_or(&def.command);
    hub_bridge::find_program(cmd, &hub_bridge::search_path())
}

/// Why a bridge attempt did not start (or failed before committing).
pub(crate) struct Skip {
    pub message: String,
    pub class: ErrorClass,
    /// Feed the failure to the router's health/cooldowns.
    pub report: bool,
}

impl Skip {
    fn local(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            class: ErrorClass::Transient,
            report: false,
        }
    }
    fn from_bridge(e: BridgeError) -> Self {
        Self {
            class: class_of(e.kind),
            message: e.message,
            report: true,
        }
    }
}

/// A started bridge run with its pre-commit events (up to the first text or the end).
pub(crate) struct Started {
    pub session: Session,
    pub pre: Vec<StreamEvent>,
    pub ended: bool,
}

fn commits(ev: &StreamEvent) -> bool {
    matches!(ev, StreamEvent::TextDelta { .. } | StreamEvent::Stop { .. })
}

/// Start the bridge for attempt `a` and read until it commits. `Err` = fall back.
pub(crate) async fn start(
    st: &AppState,
    provider: &Provider,
    a: &Attempt,
    req: &ChatRequest,
) -> Result<Started, Skip> {
    let Some((vendor, def)) = vendor_of(provider) else {
        return Err(Skip::local("bridge vendor is not supported"));
    };
    let settings = st.config.read().bridge(&provider.id);
    if !settings.enabled {
        return Err(Skip::local("bridge is disabled"));
    }
    if !req.tools.is_empty() && settings.tools == ToolsPolicy::Skip {
        return Err(Skip::local(format!(
            "skipped: request has client tools, which a CLI bridge cannot pass through \
             (bridges.{}.tools = \"skip\")",
            provider.id
        )));
    }
    let Some(permit) = st.bridges.try_acquire(&provider.id, settings.concurrency()) else {
        return Err(Skip::local(format!(
            "busy: {} {} run(s) already in progress (bridges.{}.max_concurrency)",
            settings.concurrency(),
            vendor.cli_name(),
            provider.id
        )));
    };
    let Some(program) = program(def, &settings) else {
        return Err(Skip {
            message: format!(
                "`{}` was not found on PATH: install {} and run `{}` in a terminal",
                def.command,
                vendor.cli_name(),
                def.login
            ),
            class: ErrorClass::Credential,
            report: true,
        });
    };
    let inv = Invocation::new(
        vendor,
        program,
        &a.model,
        hub_bridge::build_prompt(req),
        &def.login,
    );
    let mut session = hub_bridge::spawn(
        inv,
        SpawnOptions {
            timeout: settings.timeout(),
        },
        permit,
    )
    .await
    .map_err(Skip::from_bridge)?;
    let mut pre = Vec::new();
    loop {
        match session.next().await {
            Some(Ok(ev)) => {
                let c = commits(&ev);
                let stop = matches!(ev, StreamEvent::Stop { .. });
                pre.push(ev);
                if c {
                    return Ok(Started {
                        session,
                        pre,
                        ended: stop,
                    });
                }
            }
            Some(Err(e)) => return Err(Skip::from_bridge(e)),
            None => {
                return Err(Skip::local(format!(
                    "{} ended without output",
                    vendor.cli_name()
                )))
            }
        }
    }
}

/// Read a started run to the end and build a complete response. `Err` = fall back
/// (nothing has been sent to the client for non-streaming requests).
pub(crate) async fn collect(mut s: Started, model: &str) -> Result<ChatResponse, Skip> {
    let mut events = std::mem::take(&mut s.pre);
    if !s.ended {
        while let Some(item) = s.session.next().await {
            match item {
                Ok(ev) => {
                    let stop = matches!(ev, StreamEvent::Stop { .. });
                    events.push(ev);
                    if stop {
                        break;
                    }
                }
                Err(e) => return Err(Skip::from_bridge(e)),
            }
        }
    }
    let mut text = String::new();
    let mut usage = Usage::default();
    let mut id = String::from("bridge");
    let mut stop = None;
    for ev in events {
        match ev {
            StreamEvent::Start { id: i, .. } => id = i,
            StreamEvent::TextDelta { text: t, .. } => text.push_str(&t),
            StreamEvent::Usage { usage: u } => usage.merge_max(&u),
            StreamEvent::Stop { stop_reason } => stop = Some(stop_reason),
            _ => {}
        }
    }
    let Some(stop_reason) = stop else {
        return Err(Skip::local("the CLI ended without a result"));
    };
    Ok(ChatResponse {
        id,
        model: model.to_string(),
        content: vec![ContentPart::text(text)],
        stop_reason,
        usage,
    })
}

// ------------------------------------------------------------------ admin API

type St = State<Arc<AppState>>;

#[derive(Serialize)]
struct BridgeView {
    id: String,
    name: String,
    vendor: String,
    cli_name: &'static str,
    command: String,
    login: String,
    terms_url: Option<String>,
    docs: Option<String>,
    models: Vec<String>,
    enabled: bool,
    max_concurrency: u32,
    timeout_secs: u64,
    tools: ToolsPolicy,
    /// A config-file `command` override is set (its value is not exposed).
    command_override: bool,
    running: u32,
    detected: Detection,
    health: Option<AccountHealth>,
}

async fn view(st: &AppState, p: &Provider) -> Option<BridgeView> {
    let (vendor, def) = vendor_of(p)?;
    let settings = st.config.read().bridge(&p.id);
    let cmd = settings
        .command
        .clone()
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| def.command.clone());
    let detected = hub_bridge::detect(&cmd, &hub_bridge::search_path()).await;
    let acc = account_id(&p.id);
    let health = st
        .router
        .health_snapshot(Instant::now())
        .into_iter()
        .find(|h| h.account_id == acc);
    Some(BridgeView {
        id: p.id.clone(),
        name: p.name.clone(),
        vendor: vendor.as_str().into(),
        cli_name: vendor.cli_name(),
        command: def.command.clone(),
        login: def.login.clone(),
        terms_url: def.terms_url.clone(),
        docs: p.docs.clone(),
        models: p.models.iter().map(|m| m.id.clone()).collect(),
        enabled: settings.enabled,
        max_concurrency: settings.concurrency(),
        timeout_secs: settings.timeout().as_secs(),
        tools: settings.tools,
        command_override: settings.command.is_some(),
        running: st.bridges.running(&p.id),
        detected,
        health,
    })
}

fn bridge_provider(st: &AppState, id: &str) -> Result<Provider, Response> {
    st.registry()
        .get(id)
        .filter(|p| p.is_bridge())
        .cloned()
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, format!("unknown bridge: {id}")))
}

/// `GET /api/bridges`
pub async fn list(State(st): St) -> Response {
    let registry = st.registry();
    let provs: Vec<&Provider> = registry.providers().filter(|p| p.is_bridge()).collect();
    let views = futures::future::join_all(provs.iter().map(|p| view(&st, p))).await;
    Json(views.into_iter().flatten().collect::<Vec<_>>()).into_response()
}

#[derive(Deserialize)]
pub struct BridgePatch {
    enabled: Option<bool>,
    max_concurrency: Option<u32>,
    timeout_secs: Option<u64>,
    tools: Option<ToolsPolicy>,
}

/// `PATCH /api/bridges/{id}`. The CLI path override (`command`) is config-file only.
pub async fn patch(
    State(st): St,
    Path(id): Path<String>,
    Json(body): Json<BridgePatch>,
) -> Response {
    let p = match bridge_provider(&st, &id) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let mut cfg = st.config.read().clone();
    let entry = cfg.bridges.entry(id.clone()).or_default();
    if let Some(e) = body.enabled {
        entry.enabled = e;
    }
    if let Some(n) = body.max_concurrency {
        if !(1..=16).contains(&n) {
            return api_error(StatusCode::BAD_REQUEST, "max_concurrency must be 1..=16");
        }
        entry.max_concurrency = n;
    }
    if let Some(t) = body.timeout_secs {
        if !(5..=3600).contains(&t) {
            return api_error(StatusCode::BAD_REQUEST, "timeout_secs must be 5..=3600");
        }
        entry.timeout_secs = t;
    }
    if let Some(t) = body.tools {
        entry.tools = t;
    }
    if let Err(e) = st.save_config(cfg) {
        return crate::admin::store_err(e);
    }
    st.reload_accounts();
    tracing::info!(bridge = %id, enabled = st.config.read().bridge(&id).enabled, "bridge settings changed");
    match view(&st, &p).await {
        Some(v) => Json(v).into_response(),
        None => api_error(StatusCode::NOT_FOUND, format!("unknown bridge: {id}")),
    }
}

#[derive(Deserialize, Default)]
pub struct TestBody {
    model: Option<String>,
}

#[derive(Serialize)]
struct BridgeTest {
    ok: bool,
    latency_ms: u64,
    model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// `POST /api/bridges/{id}/test`: one tiny prompt through the CLI (works while disabled,
/// so users can check sign-in before enabling).
pub async fn test(State(st): St, Path(id): Path<String>, body: Option<Json<TestBody>>) -> Response {
    let p = match bridge_provider(&st, &id) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let model = body
        .and_then(|b| b.0.model)
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| hub_bridge::DEFAULT_MODEL.into());
    let started = Instant::now();
    let r = run_test(&st, &p, &model).await;
    let latency_ms = started.elapsed().as_millis() as u64;
    let out = match r {
        Ok(reply) => {
            st.router.report(
                &test_attempt(&p.id, &model),
                &Outcome::Success { latency_ms },
                Instant::now(),
            );
            BridgeTest {
                ok: true,
                latency_ms,
                model: format!("{}/{model}", p.id),
                reply: Some(crate::util::truncate(&reply, 200)),
                error: None,
            }
        }
        Err(e) => BridgeTest {
            ok: false,
            latency_ms,
            model: format!("{}/{model}", p.id),
            reply: None,
            error: Some(e),
        },
    };
    Json(out).into_response()
}

fn test_attempt(provider: &str, model: &str) -> Attempt {
    Attempt {
        provider: provider.into(),
        model: model.into(),
        account_id: account_id(provider),
        profile: None,
        tier: None,
        reason: "test".into(),
    }
}

async fn run_test(st: &AppState, p: &Provider, model: &str) -> Result<String, String> {
    let Some((vendor, def)) = vendor_of(p) else {
        return Err("unsupported bridge vendor".into());
    };
    let settings = st.config.read().bridge(&p.id);
    let permit = st
        .bridges
        .try_acquire(&p.id, settings.concurrency())
        .ok_or_else(|| "busy: the bridge is at its concurrency limit".to_string())?;
    let program = program(def, &settings).ok_or_else(|| {
        format!(
            "`{}` was not found on PATH: install {} and run `{}` in a terminal",
            def.command,
            vendor.cli_name(),
            def.login
        )
    })?;
    let req = ChatRequest {
        messages: vec![Message::user_text("Reply with exactly: OK")],
        ..Default::default()
    };
    let inv = Invocation::new(
        vendor,
        program,
        model,
        hub_bridge::build_prompt(&req),
        &def.login,
    );
    let session = hub_bridge::spawn(
        inv,
        SpawnOptions {
            timeout: settings.timeout().min(std::time::Duration::from_secs(120)),
        },
        permit,
    )
    .await
    .map_err(|e| e.message)?;
    let started = Started {
        session,
        pre: Vec::new(),
        ended: false,
    };
    let resp = collect(started, model).await.map_err(|s| s.message)?;
    if resp.stop_reason != StopReason::EndTurn {
        return Err("the CLI did not finish its answer".into());
    }
    Ok(resp
        .content
        .iter()
        .map(ContentPart::plain_text)
        .collect::<Vec<_>>()
        .concat())
}
