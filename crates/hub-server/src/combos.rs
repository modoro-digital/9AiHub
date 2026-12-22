//! Combo models (ADR-012): `/api/combos` CRUD and a test request. Owner only.

use std::sync::Arc;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_ir::WireFormat;
use hub_router::{validate_combos, Combo};
use serde::Serialize;
use serde_json::{json, Value};

use crate::admin::store_err;
use crate::state::AppState;
use crate::util::api_error;

type St = State<Arc<AppState>>;

/// Most combos a hub may define.
pub const MAX_COMBOS: usize = 200;

/// `GET /api/combos`
pub async fn list(State(st): St) -> Response {
    Json(st.router_config().combos).into_response()
}

fn save(st: &AppState, mut combos: Vec<Combo>) -> Result<Vec<Combo>, Response> {
    if combos.len() > MAX_COMBOS {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            format!("at most {MAX_COMBOS} combos"),
        ));
    }
    let mut cfg = st.config.read().clone();
    validate_combos(&mut combos, &st.registry(), &cfg.router.profiles)
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, e))?;
    cfg.router.combos = combos.clone();
    st.save_config(cfg).map_err(store_err)?;
    Ok(combos)
}

/// `POST /api/combos`: add one combo.
pub async fn create(State(st): St, Json(c): Json<Combo>) -> Response {
    let mut combos = st.router_config().combos;
    combos.push(c);
    match save(&st, combos) {
        Ok(list) => (StatusCode::CREATED, Json(list.last().cloned())).into_response(),
        Err(r) => r,
    }
}

fn position(combos: &[Combo], name: &str) -> Option<usize> {
    let name = name.trim().to_ascii_lowercase();
    let name = name
        .strip_prefix(hub_router::PROFILE_PREFIX)
        .unwrap_or(&name);
    combos.iter().position(|c| c.name == name)
}

/// `PUT /api/combos/{name}`: replace (and possibly rename) a combo.
pub async fn update(State(st): St, Path(name): Path<String>, Json(c): Json<Combo>) -> Response {
    let mut combos = st.router_config().combos;
    let Some(i) = position(&combos, &name) else {
        return api_error(StatusCode::NOT_FOUND, format!("no combo named '{name}'"));
    };
    combos[i] = c;
    match save(&st, combos) {
        Ok(list) => Json(list[i].clone()).into_response(),
        Err(r) => r,
    }
}

/// `DELETE /api/combos/{name}`
pub async fn delete(State(st): St, Path(name): Path<String>) -> Response {
    let mut combos = st.router_config().combos;
    let Some(i) = position(&combos, &name) else {
        return api_error(StatusCode::NOT_FOUND, format!("no combo named '{name}'"));
    };
    let removed = combos.remove(i);
    let mut cfg = st.config.read().clone();
    if let Some((pat, _)) = cfg.router.model_map.iter().find(|(_, t)| {
        let t = t.trim().to_ascii_lowercase();
        t == removed.name || t == format!("{}{}", hub_router::PROFILE_PREFIX, removed.name)
    }) {
        return api_error(
            StatusCode::BAD_REQUEST,
            format!(
                "model_map '{pat}' points to {}; change it first",
                removed.name
            ),
        );
    }
    cfg.router.combos = combos;
    if let Err(e) = st.save_config(cfg) {
        return store_err(e);
    }
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Serialize)]
pub struct ComboTest {
    pub ok: bool,
    /// `provider/model` that answered.
    pub answered_by: Option<String>,
    pub attempts: Option<u32>,
    pub latency_ms: u64,
    pub status: u16,
    pub reply: Option<String>,
    pub error: Option<String>,
}

/// `POST /api/combos/{name}/test`: send a tiny request (8 output tokens) through
/// the combo exactly as a client would, and report which target answered.
/// Planned as a remote request, so CLI-bridge targets are skipped.
pub async fn test(State(st): St, Path(name): Path<String>) -> Response {
    let cfg = st.router_config();
    let Some(c) = hub_router::find_combo(&cfg.combos, &name).cloned() else {
        return api_error(StatusCode::NOT_FOUND, format!("no combo named '{name}'"));
    };
    let body = json!({
        "model": c.name,
        "max_tokens": 8,
        "stream": false,
        "messages": [{"role": "user", "content": "Reply with OK"}],
    });
    let started = Instant::now();
    let resp = crate::proxy::handle(
        st.clone(),
        WireFormat::OpenaiChat,
        None,
        false,
        HeaderMap::new(),
        Ok(Bytes::from(body.to_string())),
    )
    .await;
    let latency_ms = started.elapsed().as_millis() as u64;
    let status = resp.status().as_u16();
    let (answered_by, attempts) = {
        let h = resp.headers();
        let get = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
        (
            get("x-9aihub-route"),
            get("x-9aihub-attempts").and_then(|a| a.parse::<u32>().ok()),
        )
    };
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap_or_default();
    let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let ok = (200..300).contains(&status);
    Json(ComboTest {
        ok,
        answered_by: if ok { answered_by } else { None },
        attempts,
        latency_ms,
        status,
        reply: v["choices"][0]["message"]["content"]
            .as_str()
            .map(|s| s.chars().take(200).collect()),
        error: (!ok).then(|| {
            v["error"]["message"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {status}"))
        }),
    })
    .into_response()
}
