//! Client-facing proxy: `/v1/messages` (Anthropic) and `/v1/chat/completions` (OpenAI).
//!
//! Flow: decode → squeeze → plan → for each attempt: encode → upstream → on 2xx
//! translate back (streams are committed only after the first upstream event).
//! Prompt bodies and secrets are never logged.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::{Stream, StreamExt};
use hub_ir::{ChatRequest, StreamEvent, Usage, WireFormat};
use hub_registry::AuthKind;
use hub_router::{classify, Attempt, ErrorClass, Outcome, RouteError, RouteRequest};
use hub_store::RequestLog;
use hub_translate::{
    decode_request, decode_response, encode_error, encode_request, encode_response, SseParser,
    StreamDecoder, StreamEncoder,
};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::state::AppState;
use crate::upstream::{self, Target};
use crate::util;

/// Max wait for the first upstream SSE event before falling back.
const FIRST_EVENT_TIMEOUT: Duration = Duration::from_secs(120);
/// Max silence between upstream chunks once streaming.
const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Overall timeout for non-streaming upstream calls.
const NON_STREAM_TIMEOUT: Duration = Duration::from_secs(600);

pub async fn anthropic_messages(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle(st, WireFormat::AnthropicMessages, headers, body).await
}

pub async fn openai_chat(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle(st, WireFormat::OpenaiChat, headers, body).await
}

/// `POST /v1/messages/count_tokens`: local estimate (no upstream call).
pub async fn count_tokens(body: Bytes) -> Response {
    let fmt = WireFormat::AnthropicMessages;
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
    } else {
        WireFormat::OpenaiChat
    };
    client_error(
        fmt,
        404,
        &format!(
            "9AIHub does not implement {} (supported: /v1/messages, /v1/chat/completions, /v1/models)",
            uri.path()
        ),
    )
}

fn client_error(fmt: WireFormat, status: u16, msg: &str) -> Response {
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    (code, Json(encode_error(fmt, status, msg))).into_response()
}

/// One failed attempt, for the route explanation and the final error.
struct Failure {
    summary: String,
    class: ErrorClass,
}

/// Per-request context carried into the streaming task.
struct Ctx {
    st: Arc<AppState>,
    fmt: WireFormat,
    started: Instant,
    log: RequestLog,
    squeeze_saved: u64,
}

impl Ctx {
    /// Fill attempt fields on the log.
    fn set_attempt(&mut self, a: &Attempt, n: usize) {
        self.log.provider = Some(a.provider.clone());
        self.log.model = Some(a.model.clone());
        self.log.account_id = Some(a.account_id.clone());
        self.log.profile = a.profile.clone();
        self.log.tier = a.tier.clone();
        self.log.attempts = n as u32;
    }

    fn finish(mut self, status: u16, error: Option<String>) {
        self.log.status = status;
        self.log.error = error;
        self.log.latency_ms = self.started.elapsed().as_millis() as u64;
        self.st.record(self.log);
    }

    fn fail(mut self, status: u16, msg: &str) -> Response {
        let fmt = self.fmt;
        if self.log.route_reason.is_empty() {
            self.log.route_reason = msg.to_string();
        }
        self.finish(status, Some(util::truncate(msg, 2000)));
        client_error(fmt, status, msg)
    }

    /// Record a successful (or mid-stream failed) exchange.
    fn complete(
        mut self,
        a: &Attempt,
        usage: Usage,
        ttft_ms: Option<u64>,
        error: Option<String>,
        note: Option<&str>,
    ) {
        let st = self.st.clone();
        let cost_usage = Usage {
            input_tokens: usage.input_tokens + usage.cache_read_tokens,
            ..usage
        };
        let cost = st.registry.cost(&a.provider, &a.model, &cost_usage);
        let latency = self.started.elapsed().as_millis() as u64;
        let now = Instant::now();
        match &error {
            None => st.router.report(
                a,
                &Outcome::Success {
                    latency_ms: ttft_ms.unwrap_or(latency),
                },
                now,
            ),
            Some(msg) => st.router.report(
                a,
                &Outcome::Failure {
                    class: ErrorClass::Transient,
                    retry_after: None,
                    message: format!("mid-stream: {msg}"),
                },
                now,
            ),
        }
        st.router.record_spend(a, cost, &util::today());
        let input_price = st
            .registry
            .get(&a.provider)
            .and_then(|p| p.model(&a.model))
            .map(|m| m.input_per_mtok)
            .unwrap_or(0.0);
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
        self.finish(200, error);
    }
}

fn route_headers(resp: &mut Response, a: &Attempt, n: usize) {
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&format!("{}/{}", a.provider, a.model)) {
        h.insert("x-9aihub-route", v);
    }
    if let Ok(v) = HeaderValue::from_str(&n.to_string()) {
        h.insert("x-9aihub-attempts", v);
    }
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

async fn handle(st: Arc<AppState>, fmt: WireFormat, headers: HeaderMap, body: Bytes) -> Response {
    let started = Instant::now();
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
            ..Default::default()
        },
        squeeze_saved: 0,
    };

    let value: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return ctx.fail(400, &format!("invalid JSON body: {e}")),
    };
    ctx.log.requested_model = value
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    ctx.log.stream = value
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut req = match decode_request(fmt, &value) {
        Ok(r) => r,
        Err(e) => return ctx.fail(400, &e.to_string()),
    };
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

    let route_req = RouteRequest {
        model: req.model.clone(),
        needs_tools: !req.tools.is_empty(),
        needs_vision: req.has_images(),
        approx_input_tokens: req.approx_input_tokens(),
    };
    st.router.roll_day(&util::today());
    let attempts = match st.router.plan(&route_req, Instant::now()) {
        Ok(a) => a,
        Err(e) => {
            let status = match e {
                RouteError::UnknownModel(_) => 400,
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
    };

    run_attempts(ctx, req, attempts, headers).await
}

async fn run_attempts(
    mut ctx: Ctx,
    req: ChatRequest,
    attempts: Vec<Attempt>,
    client_headers: HeaderMap,
) -> Response {
    let st = ctx.st.clone();
    let fmt = ctx.fmt;
    let mut failures: Vec<Failure> = Vec::new();

    for (i, a) in attempts.iter().enumerate() {
        let n = i + 1;
        let Some(provider) = st.registry.get(&a.provider) else {
            continue;
        };
        let Some(account) = st.account(&a.account_id) else {
            continue;
        };
        let who = format!("{}/{} via '{}'", a.provider, a.model, account.label);
        let secret = st.secret(&account.id);
        if provider.auth != AuthKind::None && secret.is_none() {
            failures.push(Failure {
                summary: format!("{who}: no API key stored"),
                class: ErrorClass::Credential,
            });
            continue;
        }
        let body = match encode_request(provider.wire, &req, &a.model) {
            Ok(b) => b,
            Err(e) => {
                failures.push(Failure {
                    summary: format!("{who}: cannot translate request: {e}"),
                    class: ErrorClass::Request,
                });
                continue;
            }
        };
        let target = Target {
            provider,
            account: &account,
            secret: secret.as_deref(),
        };
        let url = upstream::url(provider.wire, &target.base_url(), &a.model, req.stream);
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
        let attempt_start = Instant::now();
        let resp = match rb.send().await {
            Ok(r) => r,
            Err(e) => {
                let msg = transport_message(&e);
                let class = classify(0, &msg);
                st.router.report(
                    a,
                    &Outcome::Failure {
                        class,
                        retry_after: None,
                        message: msg.clone(),
                    },
                    Instant::now(),
                );
                tracing::warn!(route = %format!("{}/{}", a.provider, a.model), error = %msg, "upstream transport error");
                failures.push(Failure {
                    summary: format!("{who}: {msg}"),
                    class,
                });
                continue;
            }
        };

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let retry_after = upstream::retry_after(resp.headers());
            let content_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_string();
            let raw = upstream::read_capped(resp, upstream::ERROR_BODY_CAP).await;
            let msg = upstream::error_message(&raw);
            let class = classify(status, &String::from_utf8_lossy(&raw));
            st.router.report(
                a,
                &Outcome::Failure {
                    class,
                    retry_after,
                    message: format!("HTTP {status}: {msg}"),
                },
                Instant::now(),
            );
            tracing::info!(
                route = %format!("{}/{}", a.provider, a.model),
                status,
                class = class_label(class),
                "upstream error"
            );
            let summary = format!("{who}: HTTP {status} {} ({msg})", class_label(class));
            if class.should_fallback() {
                failures.push(Failure { summary, class });
                continue;
            }
            // Request-at-fault: return the real upstream error, no fallback.
            ctx.set_attempt(a, n);
            ctx.log.route_reason = explain(&a.reason, &failures);
            ctx.finish(status, Some(util::truncate(&msg, 2000)));
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST);
            let mut out = if provider.wire == fmt {
                let mut r = (code, Body::from(raw)).into_response();
                if let Ok(v) = HeaderValue::from_str(&content_type) {
                    r.headers_mut().insert(header::CONTENT_TYPE, v);
                }
                r
            } else {
                (code, Json(encode_error(fmt, status, &msg))).into_response()
            };
            route_headers(&mut out, a, n);
            return out;
        }

        if !req.stream {
            let bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    let msg = transport_message(&e);
                    report_failure(&st, a, ErrorClass::Transient, &msg);
                    failures.push(Failure {
                        summary: format!("{who}: {msg}"),
                        class: ErrorClass::Transient,
                    });
                    continue;
                }
            };
            let decoded = serde_json::from_slice::<Value>(&bytes)
                .map_err(|e| format!("invalid JSON from upstream: {e}"))
                .and_then(|v| decode_response(provider.wire, &v).map_err(|e| e.to_string()));
            let mut resp_ir = match decoded {
                Ok(r) => r,
                Err(msg) => {
                    report_failure(&st, a, ErrorClass::Transient, &msg);
                    failures.push(Failure {
                        summary: format!("{who}: {msg}"),
                        class: ErrorClass::Transient,
                    });
                    continue;
                }
            };
            if resp_ir.model.is_empty() {
                resp_ir.model = a.model.clone();
            }
            let _ = attempt_start;
            ctx.set_attempt(a, n);
            ctx.log.route_reason = explain(&a.reason, &failures);
            let usage = resp_ir.usage;
            ctx.complete(a, usage, None, None, None);
            let mut out = Json(encode_response(fmt, &resp_ir)).into_response();
            route_headers(&mut out, a, n);
            return out;
        }

        // Streaming: wait for the first upstream event before committing.
        let mut upstream_stream = Box::pin(resp.bytes_stream());
        let mut parser = SseParser::new();
        let mut decoder = StreamDecoder::new(provider.wire);
        let pre = precommit(&mut upstream_stream, &mut parser, &mut decoder).await;
        let (first_events, ended) = match pre {
            Ok(v) => v,
            Err(msg) => {
                report_failure(&st, a, ErrorClass::Transient, &msg);
                failures.push(Failure {
                    summary: format!("{who}: {msg}"),
                    class: ErrorClass::Transient,
                });
                continue;
            }
        };

        ctx.set_attempt(a, n);
        ctx.log.route_reason = explain(&a.reason, &failures);
        let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(64);
        let attempt = a.clone();
        tokio::spawn(pump(
            ctx,
            attempt,
            upstream_stream,
            parser,
            decoder,
            first_events,
            ended,
            tx,
        ));
        let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
        let mut out = Response::new(body);
        let h = out.headers_mut();
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream; charset=utf-8"),
        );
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        h.insert("x-accel-buffering", HeaderValue::from_static("no"));
        route_headers(&mut out, a, n);
        return out;
    }

    // Every attempt failed (or was skipped).
    let all_quota = !failures.is_empty()
        && failures
            .iter()
            .all(|f| matches!(f.class, ErrorClass::Credential | ErrorClass::RateLimit));
    let status = if all_quota { 429 } else { 503 };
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
    ctx.fail(status, &msg)
}

fn report_failure(st: &AppState, a: &Attempt, class: ErrorClass, msg: &str) {
    st.router.report(
        a,
        &Outcome::Failure {
            class,
            retry_after: None,
            message: msg.to_string(),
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
    util::truncate(&msg, 500)
}

type UpstreamStream =
    std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, reqwest::Error>> + Send + 'static>>;

fn is_content(ev: &StreamEvent) -> bool {
    !matches!(
        ev,
        StreamEvent::Error { .. } | StreamEvent::Stop { .. } | StreamEvent::Usage { .. }
    )
}

/// Read until the decoder yields the first event. `Err` = fall back to the next attempt.
async fn precommit<S>(
    upstream: &mut S,
    parser: &mut SseParser,
    decoder: &mut StreamDecoder,
) -> Result<(Vec<StreamEvent>, bool), String>
where
    S: Stream<Item = Result<Bytes, reqwest::Error>> + Unpin,
{
    let mut events: Vec<StreamEvent> = Vec::new();
    let deadline = Instant::now() + FIRST_EVENT_TIMEOUT;
    let mut ended = false;
    while events.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, upstream.next()).await {
            Err(_) => return Err("timed out waiting for the first stream event".into()),
            Ok(None) => {
                for ev in parser.finish() {
                    events.extend(
                        decoder
                            .feed(&ev)
                            .map_err(|e| format!("invalid upstream stream event: {e}"))?,
                    );
                }
                events.extend(decoder.finish());
                ended = true;
                break;
            }
            Ok(Some(Err(e))) => return Err(transport_message(&e)),
            Ok(Some(Ok(chunk))) => {
                for ev in parser.push(&chunk) {
                    events.extend(
                        decoder
                            .feed(&ev)
                            .map_err(|e| format!("invalid upstream stream event: {e}"))?,
                    );
                }
            }
        }
    }
    if !events.iter().any(is_content) {
        let err = events.iter().find_map(|e| match e {
            StreamEvent::Error { message } => Some(message.clone()),
            _ => None,
        });
        return Err(match err {
            Some(m) => format!("upstream stream error: {m}"),
            None => "upstream stream ended before any event".into(),
        });
    }
    Ok((events, ended))
}

struct PumpState {
    enc: StreamEncoder,
    usage: Usage,
    got_usage: bool,
    ttft_ms: Option<u64>,
    error: Option<String>,
    started: Instant,
}

impl PumpState {
    fn frames(&mut self, evs: &[StreamEvent]) -> Vec<String> {
        let mut out = Vec::new();
        for ev in evs {
            match ev {
                StreamEvent::Usage { usage } => {
                    self.usage.merge_max(usage);
                    self.got_usage = true;
                }
                StreamEvent::Error { message } => {
                    self.error.get_or_insert_with(|| message.clone());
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

#[allow(clippy::too_many_arguments)]
async fn pump(
    ctx: Ctx,
    attempt: Attempt,
    mut upstream: UpstreamStream,
    mut parser: SseParser,
    mut decoder: StreamDecoder,
    first: Vec<StreamEvent>,
    mut ended: bool,
    tx: mpsc::Sender<Result<Bytes, Infallible>>,
) {
    let mut ps = PumpState {
        enc: StreamEncoder::new(ctx.fmt),
        usage: Usage::default(),
        got_usage: false,
        ttft_ms: None,
        error: None,
        started: ctx.started,
    };
    let mut client_gone = false;
    let frames = ps.frames(&first);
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
                evs.push(StreamEvent::Error {
                    message: "upstream stream stalled (no data for 300s)".into(),
                });
                ended = true;
            }
            Ok(None) => {
                for ev in parser.finish() {
                    match decoder.feed(&ev) {
                        Ok(v) => evs.extend(v),
                        Err(e) => evs.push(StreamEvent::Error {
                            message: format!("invalid upstream stream event: {e}"),
                        }),
                    }
                }
                evs.extend(decoder.finish());
                ended = true;
            }
            Ok(Some(Err(e))) => {
                evs.push(StreamEvent::Error {
                    message: format!("upstream stream interrupted: {}", transport_message(&e)),
                });
                ended = true;
            }
            Ok(Some(Ok(chunk))) => {
                for ev in parser.push(&chunk) {
                    match decoder.feed(&ev) {
                        Ok(v) => evs.extend(v),
                        Err(e) => {
                            evs.push(StreamEvent::Error {
                                message: format!("invalid upstream stream event: {e}"),
                            });
                            ended = true;
                            break;
                        }
                    }
                }
            }
        }
        let frames = ps.frames(&evs);
        if !send_frames(&tx, frames).await {
            client_gone = true;
        }
    }
    if !client_gone {
        let tail = ps.enc.finish();
        let _ = send_frames(&tx, tail).await;
    }
    drop(tx);
    drop(upstream);
    let note = if client_gone {
        Some("client closed the stream early")
    } else {
        None
    };
    let PumpState {
        usage,
        ttft_ms,
        error,
        ..
    } = ps;
    ctx.complete(&attempt, usage, ttft_ms, error, note);
}

/// `GET /v1/models` (OpenAI list format).
pub async fn list_models(State(st): State<Arc<AppState>>) -> Response {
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
    let accounts = st.accounts();
    for p in st.registry.providers() {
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
    Json(json!({ "object": "list", "data": data })).into_response()
}
