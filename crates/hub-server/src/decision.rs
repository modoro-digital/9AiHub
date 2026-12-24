//! Decision router (ADR-017, experimental, off by default): before planning a
//! `decision` combo, ask a small decision model whether the task is easy or hard.
//!
//! Two adapters, both verified against their primary docs on 2026-12-24:
//! - **System One** (TypeSafe's wire format): `POST {base}/v1/systemone` with
//!   `{model, state, questions}`; a `choice` question answers
//!   `{type:"choice", choice, confidence, probabilities}` and the body carries
//!   `usage.input_tokens`. <https://docs.typesafe.ai/api>, <https://docs.typesafe.ai/models>.
//!   Spoken by TypeSafe Jev (`https://api.typesafe.ai`, Bearer key, $0.042 / 1M input
//!   tokens, output free), by OpenRouter (`https://openrouter.ai/api/v1/systemone`, model
//!   `typesafe/jev-1.14`, adds `usage.cost`; <https://openrouter.ai/docs/guides/community/jev.md>)
//!   and by the local Ollaya server (port 11435, no key, `model` required;
//!   <https://github.com/ollaya-dev/ollaya/blob/main/docs/api.md>).
//! - **OpenAI chat** fallback: any chat model asked for a JSON verdict, e.g. Ollama.
//!
//! Privacy: only a bounded summary (latest user message excerpt + counts) is sent; it is
//! built after Secret Shield ran and is masked again for hosted deciders; a request with
//! `x-9aihub-shield: off` never goes to a hosted decider. No prompt text is logged.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_ir::{ChatRequest, ContentPart, Role};
use hub_router::{RouteDecision, TargetClass};
use hub_store::{DecisionConfig, DecisionProvider, RequestLog, DECISION_KEY_ID};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::state::AppState;
use crate::util;

/// Name of the System One question we ask.
const QUESTION: &str = "difficulty";
/// Ledger `client_format` of decision calls.
pub const LEDGER_FORMAT: &str = "decision";
/// Sample prompt for the settings test button.
pub const SAMPLE_PROMPT: &str = "Rename the variable `x` to `count` in src/main.rs.";

const INSTRUCTIONS: &str = "Classify how hard this coding-assistant task is for an AI model.";
const EASY: &str = "Routine work a small, cheap model handles well: questions, explanations, \
                    small or mechanical edits, renames, formatting, simple shell commands.";
const HARD: &str = "Needs a strong model: multi-file changes, architecture or design, subtle \
                    debugging, complex algorithms, security-sensitive code, long multi-step plans.";

/// Built-in decider presets.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    /// Ledger provider name.
    pub ledger: &'static str,
    pub base_url: &'static str,
    pub model: &'static str,
    /// The service is run by a third party (text leaves the machine).
    pub hosted: bool,
    pub needs_key: bool,
    /// USD per 1M input tokens when the answer carries no cost.
    pub input_per_mtok: f64,
    pub system_one: bool,
    pub docs: &'static str,
}

pub fn preset(p: DecisionProvider) -> Preset {
    match p {
        // https://docs.typesafe.ai/models: base URL, Bearer auth, aliases, $42/Btok input.
        DecisionProvider::Jev => Preset {
            id: "jev",
            name: "TypeSafe Jev (hosted)",
            ledger: "typesafe",
            base_url: "https://api.typesafe.ai",
            model: "jev-latest",
            hosted: true,
            needs_key: true,
            input_per_mtok: 0.042,
            system_one: true,
            docs: "https://docs.typesafe.ai/api",
        },
        // https://openrouter.ai/models/typesafe/jev-1.14 ($0.042/M input, output free),
        // https://openrouter.ai/docs/guides/community/jev.md (/api/v1/systemone, usage.cost).
        DecisionProvider::OpenrouterJev => Preset {
            id: "openrouter-jev",
            name: "Jev via OpenRouter (hosted)",
            ledger: "openrouter",
            base_url: "https://openrouter.ai/api",
            model: "typesafe/jev-1.14",
            hosted: true,
            needs_key: true,
            input_per_mtok: 0.042,
            system_one: true,
            docs: "https://openrouter.ai/docs/guides/community/jev.md",
        },
        // https://github.com/ollaya-dev/ollaya: port 11435, TypeSafe-compatible /v1/systemone;
        // `laya` is a router over the Apache-2.0 Laya models (laya:en reads 512 tokens).
        DecisionProvider::Ollaya => Preset {
            id: "ollaya",
            name: "Ollaya (local)",
            ledger: "ollaya",
            base_url: "http://127.0.0.1:11435",
            model: "laya",
            hosted: false,
            needs_key: false,
            input_per_mtok: 0.0,
            system_one: true,
            docs: "https://github.com/ollaya-dev/ollaya",
        },
        // Ollama's OpenAI-compatible endpoint by default (see providers/ollama.toml).
        DecisionProvider::OpenaiChat => Preset {
            id: "openai-chat",
            name: "Any chat model (OpenAI-compatible)",
            ledger: "openai-chat",
            base_url: "http://127.0.0.1:11434",
            model: "qwen3.5",
            hosted: false,
            needs_key: false,
            input_per_mtok: 0.0,
            system_one: false,
            docs: "https://docs.ollama.com/api/openai-compatibility",
        },
    }
}

const ALL: [DecisionProvider; 4] = [
    DecisionProvider::Jev,
    DecisionProvider::OpenrouterJev,
    DecisionProvider::Ollaya,
    DecisionProvider::OpenaiChat,
];

/// Effective endpoint settings for one call.
#[derive(Debug, Clone)]
struct Target {
    preset: Preset,
    url: String,
    model: String,
    hosted: bool,
}

fn is_loopback(url: &str) -> bool {
    let host = reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h.eq_ignore_ascii_case("localhost")
        || h.parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

fn target(cfg: &DecisionConfig) -> Target {
    let preset = preset(cfg.provider);
    let base = if cfg.base_url.trim().is_empty() {
        preset.base_url.to_string()
    } else {
        cfg.base_url.trim().trim_end_matches('/').to_string()
    };
    let path = if preset.system_one {
        "/systemone"
    } else {
        "/chat/completions"
    };
    let url = if base.ends_with("/v1") {
        format!("{base}{path}")
    } else {
        format!("{base}/v1{path}")
    };
    let model = if cfg.model.trim().is_empty() {
        preset.model.to_string()
    } else {
        cfg.model.trim().to_string()
    };
    // Jev presets are third-party services even when the base URL is overridden
    // (regional endpoint, test double); others are hosted unless on loopback.
    let hosted = preset.hosted || !is_loopback(&base);
    Target {
        preset,
        url,
        model,
        hosted,
    }
}

/// The decider's key: the stored decision key, or (OpenRouter) an enabled OpenRouter
/// account's key.
fn api_key(st: &AppState, provider: DecisionProvider) -> Option<String> {
    if let Some(k) = st.secret(DECISION_KEY_ID).filter(|k| !k.trim().is_empty()) {
        return Some(k);
    }
    if provider == DecisionProvider::OpenrouterJev {
        return st
            .accounts()
            .iter()
            .filter(|a| a.enabled && a.provider == "openrouter")
            .find_map(|a| st.secret(&a.id));
    }
    None
}

// ------------------------------------------------------------------ summary

/// Bounded text for the decider: an excerpt of the latest user message that has text
/// (not a tool result), plus one line of counts. No system prompt, earlier turns,
/// tool output or images. `None` when there is no user text.
pub(crate) fn summary(req: &ChatRequest, max_chars: usize) -> Option<String> {
    let text = req
        .messages
        .iter()
        .rev()
        .filter(|m| m.role == Role::User)
        .find_map(|m| {
            let t: Vec<&str> = m
                .content
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text, .. } if !text.trim().is_empty() => Some(text.trim()),
                    _ => None,
                })
                .collect();
            (!t.is_empty()).then(|| t.join("\n"))
        })?;
    let excerpt = util::truncate(&text, max_chars.max(1));
    let earlier = req.messages.len().saturating_sub(1);
    Some(format!(
        "Latest user request:\n{excerpt}\n\nContext: {earlier} earlier message{}, {} tool{} \
         available, images: {}.",
        if earlier == 1 { "" } else { "s" },
        req.tools.len(),
        if req.tools.len() == 1 { "" } else { "s" },
        if req.has_images() { "yes" } else { "no" },
    ))
}

// ------------------------------------------------------------------ adapters

fn system_one_body(model: &str, state: &str) -> Value {
    json!({
        "model": model,
        "state": state,
        "questions": {
            QUESTION: {
                "type": "choice",
                "instructions": INSTRUCTIONS,
                "criteria": { "easy": EASY, "hard": HARD }
            }
        }
    })
}

fn chat_body(model: &str, state: &str) -> Value {
    json!({
        "model": model,
        "temperature": 0,
        "max_tokens": 40,
        "stream": false,
        "response_format": {"type": "json_object"},
        "messages": [
            {"role": "system", "content": format!(
                "You route tasks between AI models. {INSTRUCTIONS}\n\
                 easy: {EASY}\nhard: {HARD}\n\
                 Reply with only a JSON object: \
                 {{\"difficulty\": \"easy\" or \"hard\", \"confidence\": number from 0 to 1}}."
            )},
            {"role": "user", "content": state}
        ]
    })
}

/// A parsed verdict.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Verdict {
    pub class: TargetClass,
    pub confidence: f64,
    /// Model that answered (as reported).
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Cost reported by the service (OpenRouter `usage.cost`), if any.
    #[serde(skip)]
    pub reported_cost: Option<f64>,
}

fn class_of(s: &str) -> Option<TargetClass> {
    match s.trim().to_ascii_lowercase().as_str() {
        "easy" => Some(TargetClass::Easy),
        "hard" => Some(TargetClass::Hard),
        _ => None,
    }
}

fn unit(v: Option<f64>) -> Option<f64> {
    v.filter(|c| c.is_finite() && (0.0..=1.0).contains(c))
}

/// Parse a System One answer (TypeSafe, OpenRouter, Ollaya).
pub fn parse_system_one(v: &Value, fallback_model: &str) -> Result<Verdict, String> {
    let a = v
        .get("answers")
        .and_then(|a| a.get(QUESTION))
        .ok_or("answer has no `answers.difficulty`")?;
    let choice = a
        .get("choice")
        .and_then(Value::as_str)
        .ok_or("answer has no `choice`")?;
    let class = class_of(choice).ok_or_else(|| "answer chose an unknown label".to_string())?;
    let confidence = unit(a.get("confidence").and_then(Value::as_f64))
        .or_else(|| {
            unit(
                a.pointer(&format!("/probabilities/{choice}"))
                    .and_then(Value::as_f64),
            )
        })
        .ok_or("answer has no valid confidence")?;
    let usage = v.get("usage");
    let n = |k: &str| {
        usage
            .and_then(|u| u.get(k))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    Ok(Verdict {
        class,
        confidence,
        model: v
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(fallback_model)
            .to_string(),
        input_tokens: n("input_tokens"),
        output_tokens: n("output_tokens"),
        reported_cost: usage
            .and_then(|u| u.get("cost"))
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite() && *c >= 0.0),
    })
}

/// First balanced `{…}` in `s` that parses as JSON.
fn first_json_object(s: &str) -> Option<Value> {
    let bytes = s.as_bytes();
    let mut start = 0;
    while let Some(off) = s[start..].find('{') {
        let open = start + off;
        let (mut depth, mut in_str, mut esc) = (0i32, false, false);
        for (i, &b) in bytes.iter().enumerate().skip(open) {
            if in_str {
                match (esc, b) {
                    (true, _) => esc = false,
                    (false, b'\\') => esc = true,
                    (false, b'"') => in_str = false,
                    _ => {}
                }
                continue;
            }
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(v) = serde_json::from_str::<Value>(&s[open..=i]) {
                            if v.is_object() {
                                return Some(v);
                            }
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
        start = open + 1;
    }
    None
}

/// Parse an OpenAI chat completion whose message holds the JSON verdict.
pub fn parse_chat(v: &Value, fallback_model: &str) -> Result<Verdict, String> {
    let content = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or("chat answer has no message content")?;
    let j = first_json_object(content).ok_or("chat answer holds no JSON object")?;
    let label = ["difficulty", "class", "answer", "choice"]
        .iter()
        .find_map(|k| j.get(*k).and_then(Value::as_str))
        .ok_or("chat answer has no `difficulty`")?;
    let class = class_of(label).ok_or_else(|| "chat answer chose an unknown label".to_string())?;
    let confidence = unit(j.get("confidence").and_then(|c| {
        c.as_f64()
            .or_else(|| c.as_str().and_then(|s| s.trim().parse().ok()))
    }))
    .ok_or("chat answer has no valid confidence")?;
    let n = |k: &str| {
        v.pointer(&format!("/usage/{k}"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    Ok(Verdict {
        class,
        confidence,
        model: v
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(fallback_model)
            .to_string(),
        input_tokens: n("prompt_tokens"),
        output_tokens: n("completion_tokens"),
        reported_cost: None,
    })
}

fn cost(cfg: &DecisionConfig, t: &Target, v: &Verdict) -> f64 {
    if let Some(c) = v.reported_cost {
        return c;
    }
    let (inp, out) = if t.preset.system_one {
        // System One output tokens are free (TypeSafe pricing).
        (t.preset.input_per_mtok, 0.0)
    } else {
        (
            cfg.input_per_mtok.unwrap_or(0.0),
            cfg.output_per_mtok.unwrap_or(0.0),
        )
    };
    (v.input_tokens as f64 * inp + v.output_tokens as f64 * out) / 1e6
}

// ------------------------------------------------------------------ runtime

/// Counters shown in the dashboard (in memory, since start).
#[derive(Debug, Clone, Default, Serialize)]
pub struct DecisionStats {
    pub calls: u64,
    pub easy: u64,
    pub hard: u64,
    pub low_confidence: u64,
    pub failures: u64,
    /// Requests not sent to the decider (shield opt-out, pinned session, no text).
    pub skipped: u64,
    /// Later turns that reused their session's first-turn decision.
    pub reused: u64,
    pub cost_usd: f64,
    pub last_latency_ms: Option<u64>,
}

#[derive(Default)]
pub(crate) struct DecisionRuntime {
    memo: Mutex<HashMap<String, (TargetClass, Instant)>>,
    stats: Mutex<DecisionStats>,
}

impl DecisionRuntime {
    fn remembered(&self, session: &str, ttl: Duration, now: Instant) -> Option<TargetClass> {
        let mut m = self.memo.lock();
        match m.get_mut(session) {
            Some((c, at)) if now.saturating_duration_since(*at) < ttl => {
                *at = now;
                Some(*c)
            }
            Some(_) => {
                m.remove(session);
                None
            }
            None => None,
        }
    }

    fn remember(&self, session: &str, class: TargetClass, cap: usize, now: Instant) {
        let mut m = self.memo.lock();
        if m.len() >= cap.max(1) && !m.contains_key(session) {
            if let Some(oldest) = m
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone())
            {
                m.remove(&oldest);
            }
        }
        m.insert(session.to_string(), (class, now));
    }

    pub fn stats(&self) -> DecisionStats {
        self.stats.lock().clone()
    }
}

/// Result of one decider call (also returned by the test endpoint).
#[derive(Debug, Clone, Serialize)]
pub struct CallResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
    /// Class the router will try first (`None` = hard first, no usable verdict).
    pub class: Option<TargetClass>,
    pub note: String,
    pub latency_ms: u64,
    pub masked: usize,
    pub cost_usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn fmt_conf(c: f64) -> String {
    format!("{c:.2}")
}

/// Ask the decider about `text` (already a bounded summary). Never fails: errors,
/// timeouts and low confidence come back as `class: None` / `Hard` with a note.
/// Writes one ledger row (`client_format = "decision"`) when a call was made.
pub(crate) async fn ask(
    st: &Arc<AppState>,
    cfg: &DecisionConfig,
    text: &str,
    for_request: Option<&str>,
    key_id: Option<String>,
) -> CallResult {
    let t = target(cfg);
    // Hosted deciders get the summary masked by the Secret Shield detector,
    // whatever `[shield] mode` says (ADR-017).
    let (state_text, masked) = if t.hosted {
        let shield_cfg = st.config.read().shield.clone();
        let inputs = st.shield.inputs(st, &shield_cfg);
        let mut m = crate::shield::Masker::new(&inputs);
        let out = m.mask_str(text).unwrap_or_else(|| text.to_string());
        (out, m.distinct())
    } else {
        (text.to_string(), 0)
    };
    let key = api_key(st, cfg.provider);
    let started = Instant::now();
    let outcome: Result<Verdict, String> = if t.preset.needs_key && key.is_none() {
        Err(format!(
            "no API key for {} (add one in Settings → Decision router)",
            t.preset.name
        ))
    } else {
        let body = if t.preset.system_one {
            system_one_body(&t.model, &state_text)
        } else {
            chat_body(&t.model, &state_text)
        };
        let mut rb = st
            .client_for(&t.url)
            .post(&t.url)
            .timeout(cfg.timeout())
            .json(&body);
        if let Some(k) = &key {
            rb = rb.bearer_auth(k);
        }
        let system_one = t.preset.system_one;
        let model = t.model.clone();
        let call = async move {
            let resp = rb.send().await.map_err(|e| {
                if e.is_timeout() {
                    "timeout".to_string()
                } else if e.is_connect() {
                    "cannot connect".to_string()
                } else {
                    "transport error".to_string()
                }
            })?;
            let status = resp.status();
            if !status.is_success() {
                // Error bodies can echo the request, so only the status is kept.
                return Err(format!("HTTP {}", status.as_u16()));
            }
            let v: Value = resp
                .json()
                .await
                .map_err(|_| "answer is not JSON".to_string())?;
            if system_one {
                parse_system_one(&v, &model)
            } else {
                parse_chat(&v, &model)
            }
        };
        match tokio::time::timeout(cfg.timeout(), call).await {
            Ok(r) => r,
            Err(_) => Err("timeout".into()),
        }
    };
    let latency_ms = started.elapsed().as_millis() as u64;
    let made_call = !(t.preset.needs_key && key.is_none());
    let masked_note = if masked > 0 {
        format!(
            ", masked {masked} secret{}",
            if masked == 1 { "" } else { "s" }
        )
    } else {
        String::new()
    };

    let mut stats = st.decision.stats.lock();
    if made_call {
        stats.calls += 1;
        stats.last_latency_ms = Some(latency_ms);
    }
    let result = match outcome {
        Ok(v) => {
            let c = cost(cfg, &t, &v);
            stats.cost_usd += c;
            let (class, note) = if v.class == TargetClass::Easy && v.confidence < cfg.min_confidence
            {
                stats.low_confidence += 1;
                stats.hard += 1;
                (
                    TargetClass::Hard,
                    format!(
                        "decision: easy at confidence {} < {}, hard targets first ({}, {latency_ms} ms{masked_note})",
                        fmt_conf(v.confidence),
                        fmt_conf(cfg.min_confidence),
                        v.model
                    ),
                )
            } else {
                match v.class {
                    TargetClass::Easy => stats.easy += 1,
                    TargetClass::Hard => stats.hard += 1,
                }
                (
                    v.class,
                    format!(
                        "decision: {} (confidence {}, {}, {latency_ms} ms{masked_note})",
                        v.class.as_str(),
                        fmt_conf(v.confidence),
                        v.model
                    ),
                )
            };
            CallResult {
                ok: true,
                verdict: Some(v),
                class: Some(class),
                note,
                latency_ms,
                masked,
                cost_usd: c,
                error: None,
            }
        }
        Err(e) => {
            stats.failures += 1;
            let e = if e == "timeout" {
                format!("timeout after {} ms", cfg.timeout().as_millis())
            } else {
                e
            };
            CallResult {
                ok: false,
                verdict: None,
                class: None,
                note: format!("decision: failed ({e}); hard targets first"),
                latency_ms,
                masked,
                cost_usd: 0.0,
                error: Some(e),
            }
        }
    };
    drop(stats);

    if made_call {
        let v = result.verdict.as_ref();
        let subject = match for_request {
            Some(id) => format!("decision for request {id}"),
            None => "decision test".to_string(),
        };
        st.record(RequestLog {
            id: util::new_request_id(),
            ts_ms: util::now_ms(),
            client_format: LEDGER_FORMAT.into(),
            requested_model: t.model.clone(),
            provider: Some(t.preset.ledger.into()),
            model: Some(v.map_or_else(|| t.model.clone(), |v| v.model.clone())),
            status: if result.ok { 200 } else { 502 },
            latency_ms,
            input_tokens: v.map_or(0, |v| v.input_tokens),
            output_tokens: v.map_or(0, |v| v.output_tokens),
            cost_usd: result.cost_usd,
            attempts: 1,
            route_reason: util::redact(&format!("{subject}: {}", result.note)),
            error: result.error.clone(),
            key_id,
            ..Default::default()
        });
    }
    result
}

/// The decision for one proxied request, or `None` when the model is not a
/// `decision` combo. Called before planning.
pub(crate) async fn for_request(
    st: &Arc<AppState>,
    req: &ChatRequest,
    session: Option<&str>,
    shield_opt_out: bool,
    key_id: Option<String>,
    request_id: &str,
) -> Option<RouteDecision> {
    st.router.decision_combo(&req.model)?;
    let (cfg, sticky) = {
        let c = st.config.read();
        (c.decision.clone(), c.router.sticky.clone())
    };
    let skip = |note: &str| {
        st.decision.stats.lock().skipped += 1;
        Some(RouteDecision {
            class: None,
            note: note.to_string(),
        })
    };
    if !cfg.enabled {
        return Some(RouteDecision {
            class: None,
            note: "decision: off ([decision] enabled = false); hard targets first".into(),
        });
    }
    let now = Instant::now();
    let ttl = Duration::from_secs(sticky.ttl_secs.max(1));
    if let Some(s) = session {
        if let Some(class) = st.decision.remembered(s, ttl, now) {
            st.decision.stats.lock().reused += 1;
            return Some(RouteDecision {
                class: Some(class),
                note: format!(
                    "decision: {} (this session's first-turn decision)",
                    class.as_str()
                ),
            });
        }
        if let Some(pin) = st.router.sticky_target(s, now) {
            return skip(&format!(
                "decision: skipped (session pinned to {}/{})",
                pin.provider, pin.model
            ));
        }
    }
    let t = target(&cfg);
    if t.hosted && shield_opt_out {
        return skip(
            "decision: skipped (x-9aihub-shield: off; not sent to a hosted decider); hard \
             targets first",
        );
    }
    let Some(text) = summary(req, cfg.max_chars) else {
        return skip("decision: skipped (no user text); hard targets first");
    };
    let r = ask(st, &cfg, &text, Some(request_id), key_id).await;
    if let (Some(s), Some(class)) = (session, r.class) {
        st.decision.remember(s, class, sticky.max_sessions, now);
    }
    Some(RouteDecision {
        class: r.class,
        note: r.note,
    })
}

// ------------------------------------------------------------------ admin API

fn doc(st: &AppState) -> Value {
    let cfg = st.config.read().decision.clone();
    let t = target(&cfg);
    json!({
        "config": cfg,
        "has_key": st.secret(DECISION_KEY_ID).is_some_and(|k| !k.trim().is_empty()),
        "effective": {
            "url": t.url,
            "model": t.model,
            "hosted": t.hosted,
        },
        "presets": ALL.iter().map(|p| preset(*p)).collect::<Vec<_>>(),
        "stats": st.decision.stats(),
    })
}

/// `GET /api/decision` (owner).
pub async fn get(State(st): State<Arc<AppState>>) -> Response {
    Json(doc(&st)).into_response()
}

/// `PUT /api/decision` (owner): replace `[decision]`.
pub async fn put(State(st): State<Arc<AppState>>, Json(mut c): Json<DecisionConfig>) -> Response {
    if let Err(e) = c.validate() {
        return util::api_error(StatusCode::BAD_REQUEST, e);
    }
    let mut cfg = st.config.read().clone();
    cfg.decision = c;
    if let Err(e) = st.save_config(cfg) {
        return crate::admin::store_err(e);
    }
    Json(doc(&st)).into_response()
}

#[derive(Deserialize)]
pub struct KeyBody {
    key: String,
}

/// `PUT /api/decision/key` (owner): store the decider's API key in the secret store.
pub async fn put_key(State(st): State<Arc<AppState>>, Json(b): Json<KeyBody>) -> Response {
    let k = b.key.trim();
    if k.is_empty() || k.len() > 4096 {
        return util::api_error(StatusCode::BAD_REQUEST, "key must be 1-4096 characters");
    }
    if let Err(e) = st.secrets.set(DECISION_KEY_ID, k) {
        return crate::admin::store_err(e);
    }
    st.forget_secret(DECISION_KEY_ID);
    Json(doc(&st)).into_response()
}

/// `DELETE /api/decision/key` (owner).
pub async fn delete_key(State(st): State<Arc<AppState>>) -> Response {
    if let Err(e) = st.secrets.delete(DECISION_KEY_ID) {
        return crate::admin::store_err(e);
    }
    st.forget_secret(DECISION_KEY_ID);
    Json(doc(&st)).into_response()
}

#[derive(Deserialize, Default)]
pub struct TestBody {
    #[serde(default)]
    prompt: Option<String>,
    /// Unsaved settings to test; defaults to the saved `[decision]`.
    #[serde(default)]
    config: Option<DecisionConfig>,
}

/// `POST /api/decision/test` (owner): ask the decider about a sample prompt.
pub async fn test(State(st): State<Arc<AppState>>, body: Option<Json<TestBody>>) -> Response {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    let mut cfg = b
        .config
        .unwrap_or_else(|| st.config.read().decision.clone());
    if let Err(e) = cfg.validate() {
        return util::api_error(StatusCode::BAD_REQUEST, e);
    }
    let prompt = b
        .prompt
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| SAMPLE_PROMPT.to_string());
    let req = ChatRequest {
        model: String::new(),
        messages: vec![hub_ir::Message::user_text(prompt)],
        ..Default::default()
    };
    let text = summary(&req, cfg.max_chars).unwrap_or_default();
    let r = ask(&st, &cfg, &text, None, None).await;
    Json(r).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_system_one_answers() {
        // Shape from https://docs.typesafe.ai/api (choice answer).
        let v = json!({
            "model": "jev-1.14.0",
            "answers": {"difficulty": {"type": "choice", "choice": "easy", "confidence": 0.91,
                        "probabilities": {"easy": 0.91, "hard": 0.09}}},
            "usage": {"input_tokens": 120, "output_tokens": 3}
        });
        let r = parse_system_one(&v, "jev-latest").unwrap();
        assert_eq!(r.class, TargetClass::Easy);
        assert_eq!(r.confidence, 0.91);
        assert_eq!(r.model, "jev-1.14.0");
        assert_eq!(r.input_tokens, 120);
        assert_eq!(r.reported_cost, None);
        // OpenRouter adds usage.cost; confidence may come from probabilities only.
        let v = json!({
            "answers": {"difficulty": {"type": "choice", "choice": "hard",
                        "probabilities": {"easy": 0.2, "hard": 0.8}}},
            "usage": {"input_tokens": 10, "cost": 0.00000042}
        });
        let r = parse_system_one(&v, "typesafe/jev-1.14").unwrap();
        assert_eq!((r.class, r.confidence), (TargetClass::Hard, 0.8));
        assert_eq!(r.model, "typesafe/jev-1.14");
        assert_eq!(r.reported_cost, Some(0.00000042));
        for bad in [
            json!({}),
            json!({"answers": {"difficulty": {"choice": "medium", "confidence": 0.9}}}),
            json!({"answers": {"difficulty": {"choice": "easy", "confidence": 2.0}}}),
            json!({"answers": {"other": {"choice": "easy", "confidence": 0.9}}}),
        ] {
            assert!(parse_system_one(&bad, "m").is_err(), "{bad}");
        }
    }

    #[test]
    fn parses_chat_answers() {
        let v = json!({
            "model": "qwen3.5",
            "choices": [{"message": {"role": "assistant",
                "content": "Sure! ```json\n{\"difficulty\": \"Easy\", \"confidence\": \"0.8\"}\n```"}}],
            "usage": {"prompt_tokens": 200, "completion_tokens": 12}
        });
        let r = parse_chat(&v, "x").unwrap();
        assert_eq!((r.class, r.confidence), (TargetClass::Easy, 0.8));
        assert_eq!((r.input_tokens, r.output_tokens), (200, 12));
        let v = json!({"choices": [{"message": {"content": "{\"note\": \"a } b\", \"difficulty\": \"hard\", \"confidence\": 0.6}"}}]});
        assert_eq!(parse_chat(&v, "x").unwrap().class, TargetClass::Hard);
        for bad in [
            json!({"choices": [{"message": {"content": "easy"}}]}),
            json!({"choices": [{"message": {"content": "{\"difficulty\": \"easy\"}"}}]}),
            json!({"choices": []}),
        ] {
            assert!(parse_chat(&bad, "x").is_err(), "{bad}");
        }
    }

    #[test]
    fn summary_is_bounded_and_skips_tool_results() {
        let long = "x".repeat(5000);
        let req = ChatRequest {
            model: "auto".into(),
            system: vec![ContentPart::text("SYSTEM PROMPT SECRET")],
            messages: vec![
                hub_ir::Message::user_text("old turn"),
                hub_ir::Message::user_text(long.clone()),
                hub_ir::Message {
                    role: Role::User,
                    content: vec![ContentPart::ToolResult {
                        tool_use_id: "t1".into(),
                        content: vec![ContentPart::text("tool output")],
                        is_error: false,
                        cache_control: None,
                    }],
                },
            ],
            ..Default::default()
        };
        let s = summary(&req, 100).unwrap();
        assert!(
            s.contains(&"x".repeat(100)) && !s.contains(&"x".repeat(101)),
            "{s}"
        );
        assert!(
            !s.contains("SYSTEM PROMPT") && !s.contains("tool output") && !s.contains("old turn")
        );
        assert!(
            s.contains("2 earlier messages, 0 tools available, images: no"),
            "{s}"
        );
        let empty = ChatRequest::default();
        assert!(summary(&empty, 100).is_none());
    }

    #[test]
    fn targets_and_hosting() {
        let mut c = DecisionConfig::default();
        let t = target(&c);
        assert_eq!(t.url, "http://127.0.0.1:11435/v1/systemone");
        assert_eq!(t.model, "laya");
        assert!(!t.hosted);
        c.provider = DecisionProvider::Jev;
        let t = target(&c);
        assert_eq!(t.url, "https://api.typesafe.ai/v1/systemone");
        assert!(t.hosted);
        c.base_url = "http://127.0.0.1:9".into();
        assert!(target(&c).hosted, "Jev stays hosted even on a test URL");
        c.provider = DecisionProvider::OpenrouterJev;
        c.base_url.clear();
        assert_eq!(target(&c).url, "https://openrouter.ai/api/v1/systemone");
        c.provider = DecisionProvider::OpenaiChat;
        c.base_url = "https://api.example.com/v1".into();
        let t = target(&c);
        assert_eq!(t.url, "https://api.example.com/v1/chat/completions");
        assert!(t.hosted);
    }
}
