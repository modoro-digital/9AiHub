//! Client-facing proxy: `/v1/messages` (Anthropic), `/v1/chat/completions`
//! (OpenAI Chat) and `/v1/responses` (OpenAI Responses, ADR-006).
//!
//! Flow: decode → squeeze → plan → for each attempt: encode → upstream → on 2xx
//! translate back (streams are committed only after the first upstream event).
//! Prompt bodies and secrets are never logged.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::rejection::BytesRejection;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use futures::{Stream, StreamExt};
use hub_ir::{
    ChatRequest, ChatResponse, ContentPart, StopReason, StreamEvent, Tool, Usage, WireFormat,
};
use hub_registry::AuthKind;
use hub_router::{
    classify, Attempt, BudgetReservation, ErrorClass, Outcome, RouteError, RouteRequest,
};
use hub_store::{GuardMode, RequestLog, ShieldMode, BILLING_SUBSCRIPTION};
use hub_translate::{
    decode_request, decode_response, encode_error, encode_request, encode_response,
    encode_responses_response, recover_response, ResponsesContext, SseParser, StreamDecoder,
    StreamEncoder, StreamRecovery,
};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::auth::Principal;
use crate::auth::RequestOrigin;
use crate::keys::{Calendar, Reservation};
use crate::state::AppState;
use crate::upstream::{self, Target};
use crate::util;

/// Max wait for the first upstream content event before falling back.
const FIRST_EVENT_TIMEOUT: Duration = Duration::from_secs(120);
/// Max silence between upstream chunks once streaming.
const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Overall timeout for non-streaming upstream calls.
const NON_STREAM_TIMEOUT: Duration = Duration::from_secs(600);
/// Longest accepted `model` value.
const MAX_MODEL_CHARS: usize = 256;
/// Error recorded when the upstream stream hits EOF without a terminal event.
pub(crate) const TRUNCATED_MSG: &str = "upstream stream ended unexpectedly";
/// Upstream bytes held before the first meaningful stream event; past this the
/// stream commits anyway (ADR-014 empty-reply failover is best effort).
const PRECOMMIT_MAX_BYTES: usize = 1 << 20;
/// Failure text for a 200 answer without content (ADR-014).
const EMPTY_REPLY_MSG: &str = "empty reply (no text or tool call)";

fn origin_local(origin: Option<Extension<RequestOrigin>>) -> bool {
    origin.is_some_and(|o| o.0.local)
}

pub async fn anthropic_messages(
    State(st): State<Arc<AppState>>,
    principal: Option<Extension<Principal>>,
    origin: Option<Extension<RequestOrigin>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    handle(
        st,
        WireFormat::AnthropicMessages,
        principal,
        origin_local(origin),
        headers,
        body,
    )
    .await
}

pub async fn openai_chat(
    State(st): State<Arc<AppState>>,
    principal: Option<Extension<Principal>>,
    origin: Option<Extension<RequestOrigin>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    handle(
        st,
        WireFormat::OpenaiChat,
        principal,
        origin_local(origin),
        headers,
        body,
    )
    .await
}

/// `POST /v1/responses` (OpenAI Responses API, stateless; used by Codex CLI).
pub async fn openai_responses(
    State(st): State<Arc<AppState>>,
    principal: Option<Extension<Principal>>,
    origin: Option<Extension<RequestOrigin>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    handle(
        st,
        WireFormat::OpenaiResponses,
        principal,
        origin_local(origin),
        headers,
        body,
    )
    .await
}

/// `POST /v1/messages/count_tokens`: local estimate (no upstream call).
pub async fn count_tokens(body: Result<Bytes, BytesRejection>) -> Response {
    let fmt = WireFormat::AnthropicMessages;
    let body = match body {
        Ok(b) => b,
        Err(rej) => return body_rejection(fmt, &rej),
    };
    let v: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return client_error(fmt, 400, &format!("invalid JSON: {e}")),
    };
    let mut v = v;
    if let Some(o) = v.as_object_mut() {
        o.entry("max_tokens").or_insert(json!(1));
    }
    match decode_request(fmt, &v) {
        Ok(req) => Json(json!({ "input_tokens": req.approx_input_tokens() })).into_response(),
        Err(e) => client_error(fmt, 400, &e.to_string()),
    }
}

pub async fn v1_not_found(uri: axum::http::Uri) -> Response {
    let fmt = if uri.path().starts_with("/v1/messages") {
        WireFormat::AnthropicMessages
    } else if uri.path().starts_with("/v1/responses") {
        WireFormat::OpenaiResponses
    } else {
        WireFormat::OpenaiChat
    };
    client_error(
        fmt,
        404,
        &format!(
            "9AIHub does not implement {} (supported: /v1/messages, /v1/chat/completions, \
             /v1/responses, /v1/models)",
            uri.path()
        ),
    )
}

fn client_error(fmt: WireFormat, status: u16, msg: &str) -> Response {
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    (code, Json(encode_error(fmt, status, msg))).into_response()
}

fn body_rejection_message(rej: &BytesRejection) -> (u16, String) {
    let status = rej.status().as_u16();
    if status == 413 {
        (
            413,
            format!(
                "request body too large: 9AIHub accepts at most {} MiB per request \
                 (remove large images or attachments, or start a new conversation)",
                crate::BODY_LIMIT >> 20
            ),
        )
    } else {
        (status, rej.body_text())
    }
}

fn body_rejection(fmt: WireFormat, rej: &BytesRejection) -> Response {
    let (status, msg) = body_rejection_message(rej);
    client_error(fmt, status, &msg)
}

/// One failed attempt, for the route explanation and the final error.
struct Failure {
    summary: String,
    class: ErrorClass,
    /// Upstream `Retry-After`, if it sent one.
    retry_after: Option<Duration>,
    /// Upstream said it is overloaded (HTTP 529 / `overloaded_error`).
    overloaded: bool,
}

/// A mid-stream upstream failure.
struct StreamErr {
    message: String,
    class: ErrorClass,
}

/// Router class for an upstream error type carried in a stream error event.
fn kind_class(kind: Option<&str>) -> ErrorClass {
    match kind.map(str::to_ascii_lowercase).as_deref() {
        Some("rate_limit_error" | "rate_limit_exceeded" | "resource_exhausted") => {
            ErrorClass::RateLimit
        }
        _ => ErrorClass::Transient,
    }
}

fn is_overloaded(kind: Option<&str>) -> bool {
    kind.is_some_and(|k| k.to_ascii_lowercase().contains("overloaded"))
}

/// Per-request context carried into the streaming task. Dropping it without
/// [`Ctx::finish`] (the client went away before the response was committed)
/// records a 499 row.
struct Ctx {
    st: Arc<AppState>,
    fmt: WireFormat,
    started: Instant,
    log: RequestLog,
    squeeze_saved: u64,
    /// Responses API request facts (freeform/namespaced tools, dropped hosted tools).
    responses: Option<Arc<ResponsesContext>>,
    /// Budget reservation of the committed attempt; settled in [`Ctx::complete`],
    /// released if the context is dropped first.
    reservation: Option<BudgetReservation>,
    /// Hub-key reservation to settle when the request ends (ADR-008). Independent of
    /// the tier-budget reservation above: one counts per-key limits, the other a
    /// profile tier's daily budget.
    key_reservation: Option<Reservation>,
    /// Session hash for stickiness (ADR-014); pinned to the attempt that answers.
    session: Option<String>,
    /// Declared tools when text tool-call recovery applies (ADR-014).
    recover_tools: Option<Arc<Vec<Tool>>>,
    /// Fail over on an empty 200 answer while other attempts remain (ADR-014).
    empty_failover: bool,
    /// Notes appended to the route reason when the request ends (ADR-015 guard/shield).
    notes: Vec<String>,
    /// Runaway Guard session that this request's usage counts towards (ADR-015).
    guard_session: Option<String>,
    /// Secret Shield restore map for this request only (ADR-015).
    restorer: Option<crate::shield::Restorer>,
    done: bool,
}

impl Drop for Ctx {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        if self.log.route_reason.is_empty() {
            self.log.route_reason = "client disconnected before the response started".into();
        }
        self.finish(499, Some("client disconnected".into()));
    }
}

impl Ctx {
    /// Stream encoder for the client's format.
    fn stream_encoder(&self) -> StreamEncoder {
        let enc = StreamEncoder::new(self.fmt);
        match &self.responses {
            Some(rc) => enc.with_responses_context((**rc).clone()),
            None => enc,
        }
    }

    /// Non-streaming response body for the client's format.
    fn encode_client_response(&self, resp: &ChatResponse) -> Value {
        match &self.responses {
            Some(rc) => encode_responses_response(resp, rc),
            None => encode_response(self.fmt, resp),
        }
    }

    /// Note on responses whose request had tools 9AIHub cannot provide.
    fn warning(&self) -> Option<String> {
        let rc = self.responses.as_ref()?;
        (!rc.dropped_tools.is_empty()).then(|| {
            format!(
                "hosted tools are not supported and were ignored: {}",
                rc.dropped_tools.join(", ")
            )
        })
    }

    /// Fill attempt fields on the log.
    fn set_attempt(&mut self, a: &Attempt, n: usize) {
        self.log.provider = Some(a.provider.clone());
        self.log.model = Some(a.model.clone());
        self.log.account_id = Some(a.account_id.clone());
        self.log.profile = a.profile.clone();
        self.log.tier = a.tier.clone();
        self.log.attempts = n as u32;
    }

    fn finish(&mut self, status: u16, error: Option<String>) {
        self.done = true;
        self.log.status = status;
        for n in self.notes.drain(..) {
            if !self.log.route_reason.is_empty() {
                self.log.route_reason.push_str(" · ");
            }
            self.log.route_reason.push_str(&n);
        }
        // Defence in depth: nothing that looks like a key reaches the ledger.
        self.log.error = error.map(|e| util::truncate(&util::redact(&e), 2000));
        self.log.route_reason = util::redact(&self.log.route_reason);
        self.log.latency_ms = self.started.elapsed().as_millis() as u64;
        if let Some(r) = self.key_reservation.take() {
            self.st.key_limiter.settle(
                &r,
                self.log.input_tokens + self.log.output_tokens,
                self.log.cost_usd,
                &Calendar::now(),
            );
        }
        self.st.record(std::mem::take(&mut self.log));
    }

    fn fail(self, status: u16, msg: &str) -> Response {
        self.fail_with(status, msg, None)
    }

    fn fail_with(mut self, status: u16, msg: &str, retry_after: Option<Duration>) -> Response {
        let fmt = self.fmt;
        if self.log.route_reason.is_empty() {
            self.log.route_reason = msg.to_string();
        }
        self.finish(status, Some(msg.to_string()));
        let mut resp = client_error(fmt, status, msg);
        if let Some(d) = retry_after {
            let secs = d.as_secs() + u64::from(d.subsec_nanos() > 0);
            if let Ok(v) = HeaderValue::from_str(&secs.max(1).to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        resp
    }

    /// Runaway Guard block answer (ADR-015) in the client's wire format.
    fn guard_block(mut self, status: u16, reason: &str, remaining: Duration) -> Response {
        let fmt = self.fmt;
        let msg = crate::guard::block_message(reason, remaining);
        self.log.route_reason = format!("guard: blocked — {reason}");
        self.finish(status, Some(msg.clone()));
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::TOO_MANY_REQUESTS);
        let mut resp = (code, Json(crate::guard::block_body(fmt, status, &msg))).into_response();
        let h = resp.headers_mut();
        h.insert(
            crate::guard::GUARD_HEADER,
            HeaderValue::from_static("block"),
        );
        // Anthropic/OpenAI SDKs and Claude Code honour this and do not retry.
        h.insert("x-should-retry", HeaderValue::from_static("false"));
        let secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
        if let Ok(v) = HeaderValue::from_str(&secs.max(1).to_string()) {
            h.insert(header::RETRY_AFTER, v);
        }
        resp
    }

    /// Restore Secret Shield placeholders in a complete answer.
    fn restore(&mut self, resp: &mut ChatResponse) {
        if let Some(r) = &self.restorer {
            let n = r.restore_response(resp);
            self.note_restored(n);
        }
    }

    fn note_restored(&mut self, n: usize) {
        if n > 0 {
            self.st.shield.record_restored(n);
            self.notes.push(format!("shield: restored {n}"));
        }
    }

    /// Record a successful (or mid-stream failed) exchange.
    fn complete(
        mut self,
        a: &Attempt,
        usage: Usage,
        ttft_ms: Option<u64>,
        error: Option<StreamErr>,
        note: Option<&str>,
    ) {
        let st = self.st.clone();
        let cost_usage = Usage {
            input_tokens: usage.input_tokens + usage.cache_read_tokens,
            ..usage
        };
        let registry = st.registry();
        let on_free_tier = a.profile.as_deref() == Some(hub_router::FREE_PROFILE);
        let cost = registry.cost_on_tier(&a.provider, &a.model, &cost_usage, on_free_tier);
        let latency = self.started.elapsed().as_millis() as u64;
        let now = Instant::now();
        if let (None, Some(s)) = (&error, &self.session) {
            st.router.stick(s, a, now);
        }
        if let Some(g) = &self.guard_session {
            let tokens = usage.input_tokens
                + usage.cache_read_tokens
                + usage.cache_write_tokens
                + usage.output_tokens;
            st.guard.record_usage(g, tokens, cost);
        }
        match &error {
            None => st.router.report(
                a,
                &Outcome::Success {
                    latency_ms: ttft_ms.unwrap_or(latency),
                },
                now,
            ),
            Some(e) => st.router.report(
                a,
                &Outcome::Failure {
                    class: e.class,
                    retry_after: None,
                    message: format!("mid-stream: {}", e.message),
                },
                now,
            ),
        }
        let today = util::today();
        match self.reservation.take() {
            Some(r) => r.settle(cost, &today),
            None => st.router.record_spend(a, cost, &today),
        }
        if registry.get(&a.provider).is_some_and(|p| p.is_bridge()) {
            self.log.billing = Some(BILLING_SUBSCRIPTION.to_string());
        }
        let input_price = registry
            .get(&a.provider)
            .and_then(|p| p.model(&a.model))
            .map(|m| m.input_per_mtok)
            .unwrap_or(0.0);
        // Squeeze savings on a free-tier request save no money either.
        let input_price = if cost == 0.0 && on_free_tier {
            0.0
        } else {
            input_price
        };
        self.log.input_tokens = usage.input_tokens;
        self.log.output_tokens = usage.output_tokens;
        self.log.cache_read_tokens = usage.cache_read_tokens;
        self.log.cache_write_tokens = usage.cache_write_tokens;
        self.log.cost_usd = cost;
        self.log.ttft_ms = ttft_ms;
        self.log.squeeze_saved_tokens = self.squeeze_saved;
        self.log.saved_usd = self.squeeze_saved as f64 * input_price / 1e6;
        if let Some(n) = note {
            self.log.route_reason.push_str(" · ");
            self.log.route_reason.push_str(n);
        }
        match error {
            // The response already started with 200; the row says what happened.
            Some(e) => self.finish(502, Some(e.message)),
            None => self.finish(200, None),
        }
    }
}

fn route_headers(resp: &mut Response, a: &Attempt, n: usize) {
    route_headers_with(resp, a, n, None);
}

fn route_headers_with(resp: &mut Response, a: &Attempt, n: usize, warning: Option<&str>) {
    let h = resp.headers_mut();
    if let Some(v) = warning.and_then(|w| HeaderValue::from_str(w).ok()) {
        h.insert("x-9aihub-warning", v);
    }
    if let Ok(v) = HeaderValue::from_str(&format!("{}/{}", a.provider, a.model)) {
        h.insert("x-9aihub-route", v);
    }
    if let Ok(v) = HeaderValue::from_str(&n.to_string()) {
        h.insert("x-9aihub-attempts", v);
    }
}

fn sse_response(body: Body) -> Response {
    let mut out = Response::new(body);
    let h = out.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    out
}

fn explain(reason: &str, failures: &[Failure]) -> String {
    if failures.is_empty() {
        reason.to_string()
    } else {
        let prev: Vec<&str> = failures.iter().map(|f| f.summary.as_str()).collect();
        format!("{reason} (after: {})", prev.join("; "))
    }
}

fn class_label(c: ErrorClass) -> &'static str {
    match c {
        ErrorClass::Credential => "credential",
        ErrorClass::RateLimit => "rate limited",
        ErrorClass::Transient => "transient",
        ErrorClass::ContextOverflow => "context overflow",
        ErrorClass::Request => "request error",
    }
}

pub(crate) async fn handle(
    st: Arc<AppState>,
    fmt: WireFormat,
    principal: Option<Extension<Principal>>,
    local: bool,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let started = Instant::now();
    let hub_key = match principal {
        Some(Extension(Principal::HubKey { key, .. })) => Some(key),
        _ => None,
    };
    let client = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .and_then(util::detect_client);
    let mut ctx = Ctx {
        st: st.clone(),
        fmt,
        started,
        log: RequestLog {
            id: util::new_request_id(),
            ts_ms: util::now_ms(),
            client_format: fmt.as_str().to_string(),
            client,
            key_id: hub_key.as_ref().map(|k| k.id.clone()),
            ..Default::default()
        },
        squeeze_saved: 0,
        responses: None,
        reservation: None,
        key_reservation: None,
        session: None,
        recover_tools: None,
        empty_failover: false,
        notes: Vec::new(),
        guard_session: None,
        restorer: None,
        done: false,
    };
    // Headers added to whatever answer `run_attempts` produces.
    let mut extra_headers: Vec<(&'static str, HeaderValue)> = Vec::new();

    let body = match body {
        Ok(b) => b,
        Err(rej) => {
            let (status, msg) = body_rejection_message(&rej);
            return ctx.fail(status, &msg);
        }
    };
    let value: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return ctx.fail(400, &format!("invalid JSON body: {e}")),
    };
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    ctx.log.requested_model = util::truncate(model, MAX_MODEL_CHARS);
    ctx.log.stream = value
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if model.is_empty() {
        return ctx.fail(
            400,
            "missing required field `model` (a provider model such as `anthropic/claude-sonnet-4-5`, \
             or a profile such as `hub/balanced`)",
        );
    }
    if model.chars().count() > MAX_MODEL_CHARS {
        return ctx.fail(
            400,
            &format!("`model` is too long (max {MAX_MODEL_CHARS} characters)"),
        );
    }
    let mut req = match decode_request(fmt, &value) {
        Ok(r) => r,
        Err(e) => return ctx.fail(400, &e.to_string()),
    };
    if fmt == WireFormat::OpenaiResponses {
        let rc = ResponsesContext::from_request(&value);
        if !rc.dropped_tools.is_empty() {
            tracing::info!(tools = ?rc.dropped_tools, "responses: hosted tools dropped");
        }
        ctx.responses = Some(Arc::new(rc));
    }
    drop(value);
    drop(body);

    let squeeze_cfg = st.config.read().squeeze.clone();
    let sq = hub_squeeze::squeeze_request(&mut req, &squeeze_cfg);
    ctx.squeeze_saved = sq.est_tokens_saved;
    if sq.results_squeezed > 0 {
        tracing::debug!(
            saved_tokens = sq.est_tokens_saved,
            filters = ?sq.filters,
            "squeeze"
        );
    }

    let (sticky_on, recover_on, empty_on, guard_cfg, shield_cfg) = {
        let cfg = st.config.read();
        (
            cfg.router.sticky.enabled,
            cfg.router.recover_tool_calls,
            cfg.router.empty_reply_failover,
            cfg.guard.clone(),
            cfg.shield.clone(),
        )
    };

    // Secret Shield (ADR-015): mask on the IR, after Squeeze and before any
    // encoder, so every upstream wire format gets the masked text.
    let opt_out = headers
        .get(crate::shield::OPT_OUT_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("off"));
    if crate::shield::applies(&shield_cfg, opt_out, hub_key.is_some()) {
        let inputs = st.shield.inputs(&st, &shield_cfg);
        let mut masker = crate::shield::Masker::new(&inputs);
        masker.mask_request(&mut req);
        st.shield.record(&masker);
        let n = masker.distinct();
        if n > 0 {
            ctx.notes.push(crate::shield::note(&masker));
            if let Ok(v) = HeaderValue::from_str(&format!("masked={n}")) {
                extra_headers.push((crate::shield::OPT_OUT_HEADER, v));
            }
            if shield_cfg.mode == ShieldMode::MaskRestore {
                ctx.restorer = Some(masker.into_restorer());
            }
        }
    } else if opt_out && shield_cfg.mode != ShieldMode::Off {
        ctx.notes
            .push("shield: skipped (client sent x-9aihub-shield: off)".into());
    }

    // Session key (ADR-014): stickiness and the Runaway Guard (ADR-015).
    let scope = hub_key.as_ref().map_or("owner", |k| k.id.as_str());
    let guard_on = guard_cfg.mode != GuardMode::Off;
    let decision_on = st.config.read().decision.enabled;
    let session_hash = (sticky_on || guard_on || decision_on)
        .then(|| crate::session::session_key(scope, &headers, &req).hash);
    if sticky_on {
        ctx.session = session_hash.clone();
    }
    if let (true, Some(sess)) = (guard_on, &session_hash) {
        let meta = crate::guard::GuardMeta {
            key_id: hub_key.as_ref().map(|k| k.id.clone()),
            key_name: hub_key.as_ref().map(|k| k.name.clone()),
            client: ctx.log.client.clone(),
            model: req.model.clone(),
            caps: hub_key
                .as_ref()
                .map(|k| crate::guard::Caps {
                    session_tokens: k.limits.session_tokens,
                    session_usd: k.limits.session_usd,
                })
                .unwrap_or_default(),
        };
        let mut events = Vec::new();
        let verdict = st
            .guard
            .check(sess, &req, meta, &guard_cfg, Instant::now(), &mut events);
        crate::guard::publish(&st, events);
        match verdict {
            crate::guard::Verdict::Allow => {}
            crate::guard::Verdict::Warn { reason } => {
                ctx.notes.push(format!("guard: warn — {reason}"));
                extra_headers.push((crate::guard::GUARD_HEADER, HeaderValue::from_static("warn")));
            }
            crate::guard::Verdict::Block { reason, remaining } => {
                let status = crate::guard::block_status(guard_cfg.block_status, fmt);
                return ctx.guard_block(status, &reason, remaining);
            }
        }
        ctx.guard_session = Some(sess.clone());
    }

    // Hub-issued key limits: checked (and an estimate reserved) before any
    // routing or upstream call.
    if let Some(key) = &hub_key {
        match st.key_limiter.check_and_reserve(
            &st,
            key,
            &req.model,
            crate::keys::estimate(&req),
            Instant::now(),
            &Calendar::now(),
        ) {
            Ok(r) => ctx.key_reservation = Some(r),
            Err(e) => {
                let retry = e.retry_after_s.map(Duration::from_secs);
                return ctx.fail_with(e.status, &e.message, retry);
            }
        }
    }

    if recover_on && hub_translate::recover::applies(&req.tools, req.tool_choice.as_ref()) {
        ctx.recover_tools = Some(Arc::new(req.tools.clone()));
    }
    ctx.empty_failover = empty_on;

    // Decision router (ADR-017): only for `decision` combos; never fails the request.
    let decision = crate::decision::for_request(
        &st,
        &req,
        session_hash.as_deref(),
        opt_out,
        hub_key.as_ref().map(|k| k.id.clone()),
        &ctx.log.id,
    )
    .await;

    let route_req = RouteRequest {
        model: req.model.clone(),
        needs_tools: !req.tools.is_empty(),
        needs_vision: req.has_images(),
        approx_input_tokens: req.approx_input_tokens(),
        local,
        // ADR-012: a hub key's allowlist also filters the targets of a combo.
        allowed_models: hub_key
            .as_ref()
            .map(|k| k.limits.models.clone())
            .filter(|m| !m.is_empty()),
        session: ctx.session.clone(),
        decision,
    };
    st.router.roll_day(&util::today());
    let attempts = match st.router.plan_or_cooling(&route_req, Instant::now()) {
        Ok(a) => a,
        Err(f) => {
            if matches!(f.error, RouteError::AllUnavailable(_)) && !f.cooling.is_empty() {
                // Every candidate is cooling down locally. A transient cooldown is a
                // ranking signal, not a block, when nothing else exists: try the
                // soonest one once. Pure rate limits → 429 + Retry-After.
                if let Some(c) = f.cooling.iter().find(|c| c.class == ErrorClass::Transient) {
                    vec![c.attempt.clone()]
                } else {
                    let soonest = f.cooling[0].remaining;
                    let msg = format!(
                        "all candidates are rate limited; retry in {}s ({})",
                        soonest.as_secs() + u64::from(soonest.subsec_nanos() > 0),
                        f.error
                    );
                    return ctx.fail_with(429, &msg, Some(soonest));
                }
            } else {
                let e = f.error;
                let status = match e {
                    RouteError::UnknownModel(_) => 400,
                    RouteError::NotAllowed(_) => 403,
                    _ => 503,
                };
                let msg = match &e {
                    RouteError::NoAccounts(_) => format!(
                        "{e}. Add a provider API key in the 9AIHub app or with `9aihub add-key <provider>`"
                    ),
                    _ => e.to_string(),
                };
                return ctx.fail(status, &msg);
            }
        }
    };

    let mut resp = run_attempts(ctx, req, attempts, headers).await;
    for (k, v) in extra_headers {
        resp.headers_mut().insert(k, v);
    }
    resp
}

fn content_type(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase()
}

async fn run_attempts(
    mut ctx: Ctx,
    req: ChatRequest,
    attempts: Vec<Attempt>,
    client_headers: HeaderMap,
) -> Response {
    let st = ctx.st.clone();
    let fmt = ctx.fmt;
    let warning = ctx.warning();
    let mut failures: Vec<Failure> = Vec::new();

    let registry = st.registry();
    let approx_input = req.approx_input_tokens();
    for (i, a) in attempts.iter().enumerate() {
        let n = i + 1;
        let Some(provider) = registry.get(&a.provider) else {
            continue;
        };
        let Some(account) = st.account(&a.account_id) else {
            continue;
        };
        let who = format!("{}/{} via '{}'", a.provider, a.model, account.label);
        // ADR-018: the client sends answers back as history, so a model whose thinking is
        // bound to the exact conversation must get back exactly what it wrote: no
        // tool-call recovery for it.
        let history_immutable = provider
            .model(&a.model)
            .is_some_and(|m| m.history_immutable);
        let fail_with = |failures: &mut Vec<Failure>, msg: &str, class: ErrorClass| {
            failures.push(Failure {
                summary: format!("{who}: {msg}"),
                class,
                retry_after: None,
                overloaded: false,
            });
        };
        // Reserve the estimated cost against the tier budget before dispatching, so
        // parallel requests cannot all pass the budget check. Dropped (released) on
        // every fallback path below; settled with the actual cost on completion.
        let est = st
            .router
            .estimate_cost(&a.provider, &a.model, approx_input, req.max_tokens);
        let mut reservation = match st.router.reserve(a, est, &util::today()) {
            Ok(r) => Some(r),
            Err(msg) => {
                fail_with(&mut failures, &msg, ErrorClass::Transient);
                continue;
            }
        };
        if provider.is_bridge() {
            let started = match crate::bridge::start(&st, provider, a, &req).await {
                Ok(s) => s,
                Err(skip) => {
                    if skip.report {
                        report_failure(&st, a, skip.class, None, &skip.message);
                    }
                    tracing::info!(
                        route = %format!("{}/{}", a.provider, a.model),
                        class = class_label(skip.class),
                        "bridge attempt failed"
                    );
                    let msg = if skip.report {
                        format!(
                            "{} ({})",
                            class_label(skip.class),
                            util::scrub(&skip.message)
                        )
                    } else {
                        util::scrub(&skip.message)
                    };
                    fail_with(&mut failures, &msg, skip.class);
                    continue;
                }
            };
            if !req.stream {
                let mut resp_ir = match crate::bridge::collect(started, &a.model).await {
                    Ok(r) => r,
                    Err(skip) => {
                        if skip.report {
                            report_failure(&st, a, skip.class, None, &skip.message);
                        }
                        let msg = format!(
                            "{} ({})",
                            class_label(skip.class),
                            util::scrub(&skip.message)
                        );
                        fail_with(&mut failures, &msg, skip.class);
                        continue;
                    }
                };
                ctx.set_attempt(a, n);
                ctx.log.route_reason = explain(&a.reason, &failures);
                ctx.reservation = reservation.take();
                ctx.restore(&mut resp_ir);
                let usage = resp_ir.usage;
                let body = ctx.encode_client_response(&resp_ir);
                ctx.complete(a, usage, None, None, Some("subscription via official CLI"));
                let mut out = Json(body).into_response();
                route_headers_with(&mut out, a, n, warning.as_deref());
                return out;
            }
            ctx.set_attempt(a, n);
            ctx.log.route_reason = explain(&a.reason, &failures);
            ctx.reservation = reservation.take();
            let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(64);
            tokio::spawn(pump_bridge(ctx, a.clone(), started, tx));
            let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
            let mut out = sse_response(body);
            route_headers_with(&mut out, a, n, warning.as_deref());
            return out;
        }
        let secret = st.secret(&account.id);
        if provider.auth != AuthKind::None && secret.is_none() {
            fail_with(&mut failures, "no API key stored", ErrorClass::Credential);
            continue;
        }
        let body = match encode_request(provider.wire, &req, &a.model) {
            Ok(b) => b,
            Err(e) => {
                fail_with(
                    &mut failures,
                    &format!("cannot translate request: {e}"),
                    ErrorClass::Request,
                );
                continue;
            }
        };
        let target = Target {
            provider,
            account: &account,
            secret: secret.as_deref(),
        };
        let url = upstream::endpoint(provider, &target.base_url(), &a.model, req.stream);
        let client = st.client_for(&url);
        let mut rb = upstream::build(
            client,
            &target,
            &url,
            &body,
            req.stream,
            fmt,
            &client_headers,
        );
        if !req.stream {
            rb = rb.timeout(NON_STREAM_TIMEOUT);
        }
        drop(body);
        let resp = match rb.send().await {
            Ok(r) => r,
            Err(e) => {
                let msg = transport_message(&e);
                let class = classify(0, &msg);
                report_failure(&st, a, class, None, &msg);
                tracing::warn!(route = %format!("{}/{}", a.provider, a.model), error = %msg, "upstream transport error");
                fail_with(&mut failures, &msg, class);
                continue;
            }
        };
        // ADR-011: passive quota signal from the provider's rate-limit headers.
        crate::quota::observe_headers(&st, a, resp.headers());

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let retry_after = upstream::retry_after(resp.headers());
            let ctype = content_type(&resp);
            let ctype = if ctype.is_empty() {
                "application/json".to_string()
            } else {
                ctype
            };
            let raw = upstream::read_capped(resp, upstream::ERROR_BODY_CAP).await;
            let msg = upstream::error_message(&raw);
            let logged = util::scrub(&msg);
            let raw_text = String::from_utf8_lossy(&raw);
            let class = classify(status, &raw_text);
            report_failure(
                &st,
                a,
                class,
                retry_after,
                &format!("HTTP {status}: {logged}"),
            );
            tracing::info!(
                route = %format!("{}/{}", a.provider, a.model),
                status,
                class = class_label(class),
                "upstream error"
            );
            let summary = format!("{who}: HTTP {status} {} ({logged})", class_label(class));
            if class.should_fallback() {
                failures.push(Failure {
                    summary,
                    class,
                    retry_after,
                    overloaded: status == 529 || raw_text.contains("overloaded_error"),
                });
                continue;
            }
            // Request-at-fault: return the real upstream error, no fallback.
            ctx.set_attempt(a, n);
            ctx.log.route_reason = explain(&a.reason, &failures);
            ctx.finish(status, Some(logged));
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST);
            let mut out = if provider.wire == fmt {
                let mut r = (code, Body::from(raw)).into_response();
                if let Ok(v) = HeaderValue::from_str(&ctype) {
                    r.headers_mut().insert(header::CONTENT_TYPE, v);
                }
                r
            } else {
                (code, Json(encode_error(fmt, status, &msg))).into_response()
            };
            route_headers(&mut out, a, n);
            return out;
        }

        // Some OpenAI-compatible servers ignore `stream: true` and answer with JSON.
        let ctype = content_type(&resp);
        let json_reply = req.stream && ctype.contains("json") && !ctype.contains("event-stream");
        if !req.stream || json_reply {
            let bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    let msg = transport_message(&e);
                    report_failure(&st, a, ErrorClass::Transient, None, &msg);
                    fail_with(&mut failures, &msg, ErrorClass::Transient);
                    continue;
                }
            };
            let decoded = serde_json::from_slice::<Value>(&bytes)
                .map_err(|e| format!("invalid JSON from upstream: {e}"))
                .and_then(|v| decode_response(provider.wire, &v).map_err(|e| e.to_string()));
            let mut resp_ir = match decoded {
                Ok(r) => r,
                Err(msg) => {
                    let logged = util::scrub(&msg);
                    report_failure(&st, a, ErrorClass::Transient, None, &logged);
                    fail_with(&mut failures, &logged, ErrorClass::Transient);
                    continue;
                }
            };
            if resp_ir.model.is_empty() {
                resp_ir.model = a.model.clone();
            }
            let recovered = ctx
                .recover_tools
                .as_ref()
                .filter(|_| !history_immutable)
                .map_or(0, |t| recover_response(&mut resp_ir, t));
            if ctx.empty_failover && n < attempts.len() && is_empty_reply(&resp_ir) {
                report_failure(&st, a, ErrorClass::Transient, None, EMPTY_REPLY_MSG);
                tracing::info!(route = %format!("{}/{}", a.provider, a.model), "empty reply; trying the next candidate");
                fail_with(&mut failures, EMPTY_REPLY_MSG, ErrorClass::Transient);
                continue;
            }
            let recovered_note = recovered_note(recovered);
            ctx.restore(&mut resp_ir);
            ctx.set_attempt(a, n);
            ctx.log.route_reason = explain(&a.reason, &failures);
            ctx.reservation = reservation.take();
            let usage = resp_ir.usage;
            if json_reply {
                // Re-emit the complete answer as a stream in the client's format.
                let mut enc = ctx.stream_encoder();
                let mut frames: Vec<String> = Vec::new();
                for ev in response_events(&resp_ir) {
                    frames.extend(enc.encode(&ev));
                }
                frames.extend(enc.finish());
                let ttft = ctx_elapsed(&ctx);
                let note = join_notes(
                    Some("upstream answered stream:true with JSON; re-streamed"),
                    recovered_note.as_deref(),
                );
                ctx.complete(a, usage, Some(ttft), None, note.as_deref());
                let mut out = sse_response(Body::from(frames.concat()));
                route_headers_with(&mut out, a, n, warning.as_deref());
                return out;
            }
            let body = ctx.encode_client_response(&resp_ir);
            ctx.complete(a, usage, None, None, recovered_note.as_deref());
            let mut out = Json(body).into_response();
            route_headers_with(&mut out, a, n, warning.as_deref());
            return out;
        }

        // Streaming: commit only once the upstream produced real content.
        let mut upstream_stream: UpstreamStream = Box::pin(resp.bytes_stream());
        let mut parser = SseParser::new();
        let mut decoder = StreamDecoder::new(provider.wire);
        let allow_empty = ctx.empty_failover && n < attempts.len();
        let pre = precommit(&mut upstream_stream, &mut parser, &mut decoder, allow_empty).await;
        let pre = match pre {
            Ok(v) => v,
            Err(e) => {
                let logged = util::scrub(&e.message);
                report_failure(&st, a, e.class, None, &logged);
                failures.push(Failure {
                    summary: format!("{who}: {logged}"),
                    class: e.class,
                    retry_after: None,
                    overloaded: e.overloaded,
                });
                continue;
            }
        };

        ctx.set_attempt(a, n);
        ctx.log.route_reason = explain(&a.reason, &failures);
        ctx.reservation = reservation.take();
        if history_immutable {
            ctx.recover_tools = None;
        }
        let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(64);
        let attempt = a.clone();
        tokio::spawn(pump(
            ctx,
            attempt,
            upstream_stream,
            parser,
            decoder,
            pre,
            tx,
        ));
        let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
        let mut out = sse_response(body);
        route_headers_with(&mut out, a, n, warning.as_deref());
        return out;
    }

    // Every attempt failed (or was skipped).
    let all_quota = !failures.is_empty()
        && failures
            .iter()
            .all(|f| matches!(f.class, ErrorClass::Credential | ErrorClass::RateLimit));
    let overloaded = failures.iter().any(|f| f.overloaded)
        && failures
            .iter()
            .all(|f| matches!(f.class, ErrorClass::Transient | ErrorClass::RateLimit));
    let status = if all_quota {
        429
    } else if overloaded {
        529
    } else {
        503
    };
    let retry_after = if status == 503 {
        None
    } else {
        failures.iter().filter_map(|f| f.retry_after).min()
    };
    let detail: Vec<&str> = failures.iter().map(|f| f.summary.as_str()).collect();
    let msg = if detail.is_empty() {
        "no upstream attempt could be made".to_string()
    } else {
        format!(
            "all {} upstream attempt(s) failed: {}",
            failures.len(),
            detail.join("; ")
        )
    };
    if let Some(last) = attempts.last() {
        ctx.set_attempt(last, attempts.len());
        ctx.log.provider = None;
        ctx.log.model = None;
        ctx.log.account_id = None;
    }
    ctx.log.route_reason = msg.clone();
    ctx.fail_with(status, &msg, retry_after)
}

fn ctx_elapsed(ctx: &Ctx) -> u64 {
    ctx.started.elapsed().as_millis() as u64
}

/// IR stream events equivalent to a complete response.
pub(crate) fn response_events(resp: &ChatResponse) -> Vec<StreamEvent> {
    let mut evs = vec![
        StreamEvent::Start {
            id: resp.id.clone(),
            model: resp.model.clone(),
        },
        StreamEvent::Usage { usage: resp.usage },
    ];
    let mut index = 0usize;
    for part in &resp.content {
        match part {
            ContentPart::Text { text, .. } => {
                evs.push(StreamEvent::TextStart { index });
                evs.push(StreamEvent::TextDelta {
                    index,
                    text: text.clone(),
                });
            }
            ContentPart::Thinking { text, signature } => {
                evs.push(StreamEvent::ThinkingStart { index });
                evs.push(StreamEvent::ThinkingDelta {
                    index,
                    text: text.clone(),
                });
                if let Some(sig) = signature {
                    evs.push(StreamEvent::ThinkingSignature {
                        index,
                        signature: sig.clone(),
                    });
                }
            }
            ContentPart::RedactedThinking { data } => {
                evs.push(StreamEvent::RedactedThinking {
                    index,
                    data: data.clone(),
                });
            }
            ContentPart::ToolUse {
                id, name, input, ..
            } => {
                evs.push(StreamEvent::ToolUseStart {
                    index,
                    id: id.clone(),
                    name: name.clone(),
                });
                evs.push(StreamEvent::ToolInputDelta {
                    index,
                    partial_json: input.to_string(),
                });
            }
            _ => continue,
        }
        evs.push(StreamEvent::BlockStop { index });
        index += 1;
    }
    evs.push(StreamEvent::Stop {
        stop_reason: resp.stop_reason,
    });
    evs
}

fn report_failure(
    st: &AppState,
    a: &Attempt,
    class: ErrorClass,
    retry_after: Option<Duration>,
    msg: &str,
) {
    st.router.report(
        a,
        &Outcome::Failure {
            class,
            retry_after,
            message: util::scrub(msg),
        },
        Instant::now(),
    );
}

fn transport_message(e: &reqwest::Error) -> String {
    let kind = if e.is_timeout() {
        "timeout"
    } else if e.is_connect() {
        "connection failed"
    } else {
        "transport error"
    };
    // reqwest's Display may include the URL; it never includes headers.
    let mut msg = format!("{kind}: {e}");
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        msg.push_str(&format!(": {s}"));
        src = s.source();
    }
    util::truncate(&util::redact(&msg), 500)
}

type UpstreamStream =
    std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, reqwest::Error>> + Send + 'static>>;

/// Events that commit a stream to its attempt: real content, or a normal end.
/// `Start`, role-only chunks, usage and empty block starts do not commit, so an
/// upstream error right after `message_start` still falls back.
fn commits(ev: &StreamEvent) -> bool {
    meaningful(ev)
        || matches!(
            ev,
            StreamEvent::TextDelta { .. }
                | StreamEvent::ThinkingDelta { .. }
                | StreamEvent::Stop { .. }
        )
}

/// Content a client can use (ADR-014): non-blank text or reasoning, a tool call.
fn meaningful(ev: &StreamEvent) -> bool {
    match ev {
        StreamEvent::TextDelta { text, .. } | StreamEvent::ThinkingDelta { text, .. } => {
            !text.trim().is_empty()
        }
        StreamEvent::ToolUseStart { .. } | StreamEvent::RedactedThinking { .. } => true,
        _ => false,
    }
}

/// A 200 answer with nothing in it (ADR-014). A content-filter stop is a real answer.
pub(crate) fn is_empty_reply(r: &ChatResponse) -> bool {
    r.stop_reason != StopReason::ContentFilter
        && !r.content.iter().any(|p| match p {
            ContentPart::Text { text, .. } | ContentPart::Thinking { text, .. } => {
                !text.trim().is_empty()
            }
            ContentPart::ToolUse { .. } | ContentPart::RedactedThinking { .. } => true,
            _ => false,
        })
}

fn recovered_note(n: usize) -> Option<String> {
    (n > 0).then(|| format!("recovered {n} tool call(s) from text"))
}

fn join_notes(a: Option<&str>, b: Option<&str>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a} · {b}")),
        (Some(x), None) | (None, Some(x)) => Some(x.to_string()),
        (None, None) => None,
    }
}

/// Parse `chunk` and decode its events into `out`. `Err` = unusable upstream data.
fn feed_chunk(
    parser: &mut SseParser,
    decoder: &mut StreamDecoder,
    chunk: &[u8],
    out: &mut Vec<StreamEvent>,
) -> Result<(), String> {
    for ev in parser.push(chunk) {
        out.extend(
            decoder
                .feed(&ev)
                .map_err(|e| format!("invalid upstream stream event: {e}"))?,
        );
    }
    if let Some(e) = parser.take_error() {
        return Err(e);
    }
    Ok(())
}

/// Events at upstream EOF. Returns `true` when the stream was truncated (no
/// terminal event): then no Stop is synthesized and the caller reports an error.
fn end_of_stream(
    parser: &mut SseParser,
    decoder: &mut StreamDecoder,
    out: &mut Vec<StreamEvent>,
) -> bool {
    for ev in parser.finish() {
        match decoder.feed(&ev) {
            Ok(v) => out.extend(v),
            Err(e) => {
                out.push(StreamEvent::error(format!(
                    "invalid upstream stream event: {e}"
                )));
                return false;
            }
        }
    }
    if let Some(e) = parser.take_error() {
        out.push(StreamEvent::error(e));
        return false;
    }
    if out.iter().any(|e| matches!(e, StreamEvent::Error { .. })) {
        return false;
    }
    if !decoder.saw_terminal() {
        return true;
    }
    out.extend(decoder.finish());
    false
}

/// Why an attempt failed before its stream was committed.
struct PreFail {
    message: String,
    class: ErrorClass,
    overloaded: bool,
}

impl PreFail {
    fn transient(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            class: ErrorClass::Transient,
            overloaded: false,
        }
    }
}

/// Buffered events from before the commit point.
struct Pre {
    events: Vec<StreamEvent>,
    ended: bool,
}

fn first_error(events: &[StreamEvent]) -> Option<PreFail> {
    events.iter().find_map(|e| match e {
        StreamEvent::Error { message, kind } => Some(PreFail {
            message: format!("upstream stream error: {message}"),
            class: kind_class(kind.as_deref()),
            overloaded: is_overloaded(kind.as_deref()),
        }),
        _ => None,
    })
}

/// Read until the stream commits (first content event). `Err` = fall back to
/// the next attempt; nothing has been sent to the client yet.
///
/// With `allow_empty` (ADR-014: another attempt remains), only meaningful content
/// commits; an answer that stops without any is an empty reply → `Err`.
async fn precommit<S>(
    upstream: &mut S,
    parser: &mut SseParser,
    decoder: &mut StreamDecoder,
    allow_empty: bool,
) -> Result<Pre, PreFail>
where
    S: Stream<Item = Result<Bytes, reqwest::Error>> + Unpin,
{
    let mut events: Vec<StreamEvent> = Vec::new();
    let deadline = Instant::now() + FIRST_EVENT_TIMEOUT;
    let mut held_bytes = 0usize;
    let commit = |events: &[StreamEvent], held_bytes: usize| -> Option<Result<(), PreFail>> {
        if !allow_empty || held_bytes > PRECOMMIT_MAX_BYTES {
            return events.iter().any(commits).then_some(Ok(()));
        }
        if events.iter().any(meaningful) {
            return Some(Ok(()));
        }
        events
            .iter()
            .any(|e| matches!(e, StreamEvent::Stop { .. }))
            .then(|| Err(PreFail::transient(EMPTY_REPLY_MSG)))
    };
    loop {
        if let Some(f) = first_error(&events) {
            return Err(f);
        }
        match commit(&events, held_bytes) {
            Some(Ok(())) => {
                return Ok(Pre {
                    events,
                    ended: false,
                })
            }
            Some(Err(f)) => return Err(f),
            None => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, upstream.next()).await {
            Err(_) => {
                return Err(PreFail::transient(
                    "timed out waiting for the first stream event",
                ))
            }
            Ok(None) => {
                let truncated = end_of_stream(parser, decoder, &mut events);
                if let Some(f) = first_error(&events) {
                    return Err(f);
                }
                if truncated {
                    let saw_content = events.iter().any(commits);
                    return Err(PreFail::transient(if saw_content {
                        TRUNCATED_MSG
                    } else {
                        "upstream stream ended before any content"
                    }));
                }
                match commit(&events, held_bytes) {
                    Some(Ok(())) => {
                        return Ok(Pre {
                            events,
                            ended: true,
                        })
                    }
                    Some(Err(f)) => return Err(f),
                    None => {}
                }
                return Err(PreFail::transient(
                    "upstream stream ended before any content",
                ));
            }
            Ok(Some(Err(e))) => return Err(PreFail::transient(transport_message(&e))),
            Ok(Some(Ok(chunk))) => {
                held_bytes += chunk.len();
                feed_chunk(parser, decoder, &chunk, &mut events).map_err(PreFail::transient)?;
            }
        }
    }
}

struct PumpState {
    enc: StreamEncoder,
    usage: Usage,
    ttft_ms: Option<u64>,
    error: Option<StreamErr>,
    started: Instant,
}

impl PumpState {
    fn frames(&mut self, evs: &[StreamEvent]) -> Vec<String> {
        let mut out = Vec::new();
        for ev in evs {
            match ev {
                StreamEvent::Usage { usage } => {
                    self.usage.merge_max(usage);
                }
                StreamEvent::Error { message, kind } => {
                    self.error.get_or_insert_with(|| StreamErr {
                        message: util::scrub(message),
                        class: kind_class(kind.as_deref()),
                    });
                }
                StreamEvent::TextDelta { .. }
                | StreamEvent::ThinkingDelta { .. }
                | StreamEvent::RedactedThinking { .. }
                | StreamEvent::ToolUseStart { .. }
                | StreamEvent::ToolInputDelta { .. } => {
                    let started = self.started;
                    self.ttft_ms
                        .get_or_insert_with(|| started.elapsed().as_millis() as u64);
                }
                _ => {}
            }
            out.extend(self.enc.encode(ev));
        }
        out
    }
}

async fn send_frames(tx: &mpsc::Sender<Result<Bytes, Infallible>>, frames: Vec<String>) -> bool {
    if frames.is_empty() {
        return true;
    }
    let joined: String = frames.concat();
    tx.send(Ok(Bytes::from(joined))).await.is_ok()
}

async fn pump(
    mut ctx: Ctx,
    attempt: Attempt,
    mut upstream: UpstreamStream,
    mut parser: SseParser,
    mut decoder: StreamDecoder,
    pre: Pre,
    tx: mpsc::Sender<Result<Bytes, Infallible>>,
) {
    let mut ps = PumpState {
        enc: ctx.stream_encoder(),
        usage: Usage::default(),
        ttft_ms: None,
        error: None,
        started: ctx.started,
    };
    let mut ended = pre.ended;
    let mut client_gone = false;
    let mut recovery = ctx
        .recover_tools
        .as_ref()
        .map(|t| StreamRecovery::new((**t).clone()));
    // ADR-015: placeholders are restored after tool-call recovery.
    let mut restore = ctx.restorer.as_ref().map(|r| r.stream());
    let mut filter = |evs: Vec<StreamEvent>, end: bool| -> Vec<StreamEvent> {
        let mut evs = match recovery.as_mut() {
            Some(r) => {
                let mut out: Vec<StreamEvent> = evs.into_iter().flat_map(|e| r.push(e)).collect();
                if end {
                    out.extend(r.finish());
                }
                out
            }
            None => evs,
        };
        if let Some(r) = restore.as_mut() {
            evs = evs.into_iter().flat_map(|e| r.push(e)).collect();
            if end {
                evs.extend(r.finish());
            }
        }
        evs
    };
    let frames = ps.frames(&filter(pre.events, false));
    if !send_frames(&tx, frames).await {
        client_gone = true;
    }
    while !ended && !client_gone {
        let next = tokio::select! {
            r = tokio::time::timeout(STREAM_IDLE_TIMEOUT, upstream.next()) => r,
            _ = tx.closed() => { client_gone = true; break; }
        };
        let mut evs: Vec<StreamEvent> = Vec::new();
        match next {
            Err(_) => {
                evs.push(StreamEvent::error(format!(
                    "upstream stream stalled (no data for {}s)",
                    STREAM_IDLE_TIMEOUT.as_secs()
                )));
                ended = true;
            }
            Ok(None) => {
                if end_of_stream(&mut parser, &mut decoder, &mut evs) {
                    evs.push(StreamEvent::error(TRUNCATED_MSG));
                }
                ended = true;
            }
            Ok(Some(Err(e))) => {
                evs.push(StreamEvent::error(format!(
                    "upstream stream interrupted: {}",
                    transport_message(&e)
                )));
                ended = true;
            }
            Ok(Some(Ok(chunk))) => {
                if let Err(msg) = feed_chunk(&mut parser, &mut decoder, &chunk, &mut evs) {
                    evs.push(StreamEvent::error(msg));
                    ended = true;
                }
            }
        }
        if evs.iter().any(|e| matches!(e, StreamEvent::Error { .. })) {
            ended = true;
        }
        let frames = ps.frames(&filter(evs, false));
        if !send_frames(&tx, frames).await {
            client_gone = true;
        }
        // Parsing is CPU work: let other tasks run between upstream chunks.
        tokio::task::yield_now().await;
    }
    let held = filter(Vec::new(), true);
    if !client_gone && !send_frames(&tx, ps.frames(&held)).await {
        client_gone = true;
    }
    let recovered = recovery.as_ref().map_or(0, |r| r.recovered());
    let restored = restore.as_ref().map_or(0, |r| r.restored());
    ctx.note_restored(restored);
    if !client_gone {
        let tail = ps.enc.finish();
        let _ = send_frames(&tx, tail).await;
    }
    drop(tx);
    drop(upstream);
    let recovered = recovered_note(recovered);
    let note = join_notes(
        client_gone.then_some("client closed the stream early"),
        recovered.as_deref(),
    );
    let note = note.as_deref();
    let PumpState {
        usage,
        ttft_ms,
        error,
        ..
    } = ps;
    ctx.complete(&attempt, usage, ttft_ms, error, note);
}

/// Stream a committed CLI-bridge run to the client. A client disconnect drops the
/// session, which kills the CLI's process group (ADR-009).
async fn pump_bridge(
    mut ctx: Ctx,
    attempt: Attempt,
    started: crate::bridge::Started,
    tx: mpsc::Sender<Result<Bytes, Infallible>>,
) {
    let crate::bridge::Started {
        mut session,
        pre,
        mut ended,
    } = started;
    let mut ps = PumpState {
        enc: ctx.stream_encoder(),
        usage: Usage::default(),
        ttft_ms: None,
        error: None,
        started: ctx.started,
    };
    let mut restore = ctx.restorer.as_ref().map(|r| r.stream());
    let mut filter = |evs: Vec<StreamEvent>| -> Vec<StreamEvent> {
        match restore.as_mut() {
            Some(r) => evs.into_iter().flat_map(|e| r.push(e)).collect(),
            None => evs,
        }
    };
    let mut client_gone = !send_frames(&tx, ps.frames(&filter(pre))).await;
    while !ended && !client_gone {
        let next = tokio::select! {
            n = session.next() => n,
            _ = tx.closed() => { client_gone = true; break; }
        };
        let evs = match next {
            Some(Ok(ev)) => {
                ended = matches!(ev, StreamEvent::Stop { .. });
                vec![ev]
            }
            Some(Err(e)) => {
                ended = true;
                let msg = util::scrub(&e.message);
                ps.error = Some(StreamErr {
                    message: msg.clone(),
                    class: crate::bridge::class_of(e.kind),
                });
                vec![StreamEvent::error(msg)]
            }
            None => {
                ended = true;
                vec![StreamEvent::error(TRUNCATED_MSG)]
            }
        };
        if !send_frames(&tx, ps.frames(&filter(evs))).await {
            client_gone = true;
        }
    }
    if let Some(r) = restore.as_mut() {
        let held = r.finish();
        if !client_gone && !send_frames(&tx, ps.frames(&held)).await {
            client_gone = true;
        }
    }
    let restored = restore.as_ref().map_or(0, |r| r.restored());
    ctx.note_restored(restored);
    if !client_gone {
        let tail = ps.enc.finish();
        let _ = send_frames(&tx, tail).await;
    }
    drop(tx);
    // Kills and reaps the CLI if it is still running.
    drop(session);
    let note = if client_gone {
        "subscription via official CLI · client closed the stream early"
    } else {
        "subscription via official CLI"
    };
    let PumpState {
        usage,
        ttft_ms,
        error,
        ..
    } = ps;
    ctx.complete(&attempt, usage, ttft_ms, error, Some(note));
}

/// `GET /v1/models` (OpenAI list format).
pub async fn list_models(
    State(st): State<Arc<AppState>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let key = match principal {
        Some(Extension(Principal::HubKey { key, .. })) => Some(key),
        _ => None,
    };
    let allowed = |id: &str| {
        key.as_ref()
            .is_none_or(|k| crate::keys::model_allowed(&k.limits, id))
    };
    let cfg = st.router_config();
    let mut data: Vec<Value> = cfg
        .profiles
        .iter()
        .map(|p| {
            json!({
                "id": format!("{}{}", hub_router::PROFILE_PREFIX, p.id),
                "object": "model",
                "created": 0,
                "owned_by": "9aihub",
            })
        })
        .collect();
    // Combos (ADR-012) are called by their bare name.
    for c in &cfg.combos {
        data.push(json!({
            "id": c.name,
            "object": "model",
            "created": 0,
            "owned_by": "9aihub-combo",
        }));
    }
    let accounts = st.accounts();
    let registry = st.registry();
    for p in registry.providers() {
        if !accounts.iter().any(|a| a.enabled && a.provider == p.id) {
            continue;
        }
        for m in &p.models {
            data.push(json!({
                "id": format!("{}/{}", p.id, m.id),
                "object": "model",
                "created": 0,
                "owned_by": p.id,
            }));
        }
    }
    data.retain(|m| m["id"].as_str().is_some_and(allowed));
    Json(json!({ "object": "list", "data": data })).into_response()
}
