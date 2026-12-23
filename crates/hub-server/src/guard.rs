//! Runaway Guard (ADR-015): stop agent sessions that loop or burn tokens.
//!
//! Per session (the ADR-014 session key, a hex digest) the guard keeps a few
//! counters in memory: an rpm window, tokens and USD since start/resume, a
//! strike count and the block state. Repetition is read from the request's own
//! history (hashes of the trailing assistant turns), so nothing about prompts
//! is stored. Every check is O(1) apart from hashing at most the identical
//! trailing turns.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_ir::{ChatRequest, ContentPart, Message, Role, WireFormat};
use hub_store::{BlockStatus, GuardConfig, GuardMode};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};

use crate::state::{AppState, HubEvent};
use crate::util::{api_error, now_ms};

/// Response header carrying `warn` / `block`.
pub const GUARD_HEADER: &str = "x-9aihub-guard";
/// Length of the session id shown in the dashboard and CLI.
pub const SHORT_ID: usize = 12;
/// Most trailing turns hashed per request.
const MAX_SCAN_TURNS: usize = 256;
const MINUTE: Duration = Duration::from_secs(60);

/// Signature of the trailing run of identical assistant turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Repeat {
    pub sig: u64,
    pub count: u32,
    /// `true` when the turn is a tool call (else assistant text).
    pub tool: bool,
}

fn hash_parts(h: &mut DefaultHasher, parts: &[ContentPart]) {
    for p in parts {
        match p {
            ContentPart::Text { text, .. } => {
                "t".hash(h);
                text.trim().hash(h);
            }
            ContentPart::ToolResult {
                content, is_error, ..
            } => {
                "r".hash(h);
                is_error.hash(h);
                hash_parts(h, content);
            }
            ContentPart::Image { source, .. } => {
                "i".hash(h);
                serde_json::to_string(source).unwrap_or_default().hash(h);
            }
            _ => {}
        }
    }
}

/// Hash of one assistant turn and the user messages that answer it, or `None`
/// for a turn with no text and no tool call.
fn turn_sig(assistant: &Message, replies: &[Message]) -> Option<(u64, bool)> {
    let mut h = DefaultHasher::new();
    let mut any = false;
    let mut tool = false;
    for p in &assistant.content {
        match p {
            ContentPart::ToolUse { name, input, .. } => {
                // The call id is unique per call: never part of the signature.
                "u".hash(&mut h);
                name.hash(&mut h);
                serde_json::to_string(input)
                    .unwrap_or_default()
                    .hash(&mut h);
                any = true;
                tool = true;
            }
            ContentPart::Text { text, .. } if !text.trim().is_empty() => {
                "a".hash(&mut h);
                text.trim().hash(&mut h);
                any = true;
            }
            _ => {}
        }
    }
    if !any {
        return None;
    }
    for m in replies {
        let has_results = m
            .content
            .iter()
            .any(|p| matches!(p, ContentPart::ToolResult { .. }));
        if has_results {
            // Only the results: agents add changing reminders as text next to them.
            let results: Vec<ContentPart> = m
                .content
                .iter()
                .filter(|p| matches!(p, ContentPart::ToolResult { .. }))
                .cloned()
                .collect();
            hash_parts(&mut h, &results);
        } else {
            hash_parts(&mut h, &m.content);
        }
    }
    Some((h.finish(), tool))
}

/// The run of identical assistant turns at the end of the history.
pub(crate) fn trailing_repeat(req: &ChatRequest) -> Option<Repeat> {
    let msgs = &req.messages;
    let mut first: Option<(u64, bool)> = None;
    let mut count = 0u32;
    let mut end = msgs.len();
    let mut seen = 0usize;
    for i in (0..msgs.len()).rev() {
        if msgs[i].role != Role::Assistant {
            continue;
        }
        let replies = &msgs[i + 1..end];
        end = i;
        let Some(sig) = turn_sig(&msgs[i], replies) else {
            continue;
        };
        seen += 1;
        match first {
            None => {
                first = Some(sig);
                count = 1;
            }
            Some(f) if f == sig => count += 1,
            Some(_) => break,
        }
        if seen >= MAX_SCAN_TURNS {
            break;
        }
    }
    first.map(|(sig, tool)| Repeat { sig, count, tool })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GuardState {
    Ok,
    Warned,
    Blocked,
}

/// Facts shown in the dashboard (no prompt text).
#[derive(Debug, Clone, Default)]
pub(crate) struct GuardMeta {
    pub key_id: Option<String>,
    pub key_name: Option<String>,
    pub client: Option<String>,
    pub model: String,
    /// Per-key caps replacing the global ones.
    pub caps: Caps,
}

/// Per-key caps (ADR-008 limits) replacing the global ones.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Caps {
    pub session_tokens: Option<u64>,
    pub session_usd: Option<f64>,
}

struct Session {
    meta: GuardMeta,
    first_seen_ms: i64,
    last_seen: Instant,
    last_seen_ms: i64,
    requests: u64,
    window: VecDeque<Instant>,
    tokens: u64,
    usd: f64,
    completed: u64,
    base_tokens: u64,
    base_usd: f64,
    last_repeat: Option<Repeat>,
    repeat_floor: Option<Repeat>,
    strikes: u32,
    state: GuardState,
    blocked_until: Option<Instant>,
    blocked_until_ms: Option<i64>,
    reason: Option<String>,
    since_ms: Option<i64>,
    blocked_requests: u64,
    saved_tokens: u64,
    saved_usd: f64,
}

impl Session {
    fn new(meta: GuardMeta, now: Instant, now_ms: i64) -> Self {
        Self {
            meta,
            first_seen_ms: now_ms,
            last_seen: now,
            last_seen_ms: now_ms,
            requests: 0,
            window: VecDeque::new(),
            tokens: 0,
            usd: 0.0,
            completed: 0,
            base_tokens: 0,
            base_usd: 0.0,
            last_repeat: None,
            repeat_floor: None,
            strikes: 0,
            state: GuardState::Ok,
            blocked_until: None,
            blocked_until_ms: None,
            reason: None,
            since_ms: None,
            blocked_requests: 0,
            saved_tokens: 0,
            saved_usd: 0.0,
        }
    }

    /// Clear the block and start counting afresh (resume or expiry).
    fn rebase(&mut self) {
        self.state = GuardState::Ok;
        self.strikes = 0;
        self.blocked_until = None;
        self.blocked_until_ms = None;
        self.reason = None;
        self.since_ms = None;
        self.base_tokens = self.tokens;
        self.base_usd = self.usd;
        self.window.clear();
        self.repeat_floor = self.last_repeat;
    }

    fn avg(&self) -> (u64, f64) {
        if self.completed == 0 {
            return (0, 0.0);
        }
        (
            self.tokens / self.completed,
            self.usd / self.completed as f64,
        )
    }
}

/// Totals since the hub started.
#[derive(Debug, Clone, Default, Serialize)]
pub struct GuardTotals {
    pub warnings: u64,
    pub blocks: u64,
    pub blocked_requests: u64,
    pub saved_tokens: u64,
    pub saved_usd: f64,
    pub resumed: u64,
}

/// One session in `GET /api/guard` / `9aihub guard list`.
#[derive(Debug, Clone, Serialize)]
pub struct SessionView {
    pub id: String,
    pub state: GuardState,
    pub reason: Option<String>,
    pub since_ms: Option<i64>,
    pub blocked_until_ms: Option<i64>,
    pub key_id: Option<String>,
    pub key_name: Option<String>,
    pub client: Option<String>,
    pub model: String,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub requests: u64,
    pub tokens: u64,
    pub cost_usd: f64,
    pub requests_last_minute: usize,
    pub blocked_requests: u64,
    pub saved_tokens: u64,
    pub saved_usd: f64,
}

/// What to do with a request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Verdict {
    Allow,
    Warn { reason: String },
    Block { reason: String, remaining: Duration },
}

/// A state change, for the dashboard event stream.
#[derive(Debug, Clone, Serialize)]
pub struct GuardEvent {
    pub id: String,
    pub action: &'static str,
    pub reason: Option<String>,
    pub key_name: Option<String>,
    pub client: Option<String>,
    pub ts_ms: i64,
    pub blocked_until_ms: Option<i64>,
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, Session>,
    totals: GuardTotals,
}

#[derive(Default)]
pub(crate) struct Guard {
    inner: Mutex<Inner>,
}

fn short(id: &str) -> String {
    id.chars().take(SHORT_ID).collect()
}

pub(crate) fn fmt_wait(d: Duration) -> String {
    let s = d.as_secs() + u64::from(d.subsec_nanos() > 0);
    let (m, s) = (s / 60, s % 60);
    match (m, s) {
        (0, s) => format!("{s}s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s}s"),
    }
}

fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

impl Guard {
    fn evict(inner: &mut Inner, cfg: &GuardConfig, now: Instant) {
        if inner.sessions.len() < cfg.max_sessions.max(1) {
            return;
        }
        let idle = Duration::from_secs(cfg.idle_secs);
        inner.sessions.retain(|_, s| {
            s.state == GuardState::Blocked || now.duration_since(s.last_seen) < idle
        });
        while inner.sessions.len() >= cfg.max_sessions.max(1) {
            let Some(oldest) = inner
                .sessions
                .iter()
                .min_by_key(|(_, s)| (s.state == GuardState::Blocked, s.last_seen))
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            inner.sessions.remove(&oldest);
        }
    }

    /// Check one request. `events` receives state changes.
    pub fn check(
        &self,
        session: &str,
        req: &ChatRequest,
        meta: GuardMeta,
        cfg: &GuardConfig,
        now: Instant,
        events: &mut Vec<GuardEvent>,
    ) -> Verdict {
        if cfg.mode == GuardMode::Off {
            return Verdict::Allow;
        }
        let ts = now_ms();
        let caps = meta.caps;
        let repeat = trailing_repeat(req);
        let mut guard = self.inner.lock();
        let inner = &mut *guard;
        if !inner.sessions.contains_key(session) {
            Self::evict(inner, cfg, now);
        }
        let Inner { sessions, totals } = inner;
        let s = sessions
            .entry(session.to_string())
            .or_insert_with(|| Session::new(meta.clone(), now, ts));
        // Idle too long: a new session with the same key.
        if s.state != GuardState::Blocked
            && now.duration_since(s.last_seen) >= Duration::from_secs(cfg.idle_secs)
        {
            *s = Session::new(meta.clone(), now, ts);
        }
        s.meta = meta;
        s.last_seen = now;
        s.last_seen_ms = ts;
        s.requests += 1;
        let ev = |s: &Session, action: &'static str| GuardEvent {
            id: short(session),
            action,
            reason: s.reason.clone(),
            key_name: s.meta.key_name.clone(),
            client: s.meta.client.clone(),
            ts_ms: ts,
            blocked_until_ms: s.blocked_until_ms,
        };

        if let Some(until) = s.blocked_until {
            if now < until {
                let (t, u) = s.avg();
                s.blocked_requests += 1;
                s.saved_tokens += t;
                s.saved_usd += u;
                totals.blocked_requests += 1;
                totals.saved_tokens += t;
                totals.saved_usd += u;
                s.last_repeat = repeat;
                return Verdict::Block {
                    reason: s.reason.clone().unwrap_or_default(),
                    remaining: until - now,
                };
            }
            events.push(ev(s, "expired"));
            s.last_repeat = repeat.or(s.last_repeat);
            s.rebase();
        }

        // Velocity window (bounded: at most max_rpm + 1 entries).
        while s
            .window
            .front()
            .is_some_and(|t| now.duration_since(*t) >= MINUTE)
        {
            s.window.pop_front();
        }
        s.window.push_back(now);
        let cap_len = (cfg.max_rpm as usize).saturating_add(1).max(1);
        while s.window.len() > cap_len {
            s.window.pop_front();
        }

        s.last_repeat = repeat;
        let mut reason: Option<String> = None;
        if let Some(r) = repeat {
            let floor = s
                .repeat_floor
                .filter(|f| f.sig == r.sig)
                .map_or(0, |f| f.count);
            let n = r.count.saturating_sub(floor);
            if cfg.repeat_turns > 0 && n >= cfg.repeat_turns {
                reason = Some(if r.tool {
                    format!(
                        "the same tool call with the same result repeated {} times",
                        r.count
                    )
                } else {
                    format!("the same assistant reply repeated {} times", r.count)
                });
            }
        }
        if reason.is_none() && cfg.max_rpm > 0 && s.window.len() > cfg.max_rpm as usize {
            reason = Some(format!(
                "more than {} requests in one minute in this session",
                cfg.max_rpm
            ));
        }
        let cap_tokens = caps.session_tokens.unwrap_or(cfg.session_tokens);
        let used_tokens = s.tokens.saturating_sub(s.base_tokens);
        if reason.is_none() && cap_tokens > 0 && used_tokens > cap_tokens {
            reason = Some(format!(
                "this session used {} tokens (cap {})",
                fmt_tokens(used_tokens),
                fmt_tokens(cap_tokens)
            ));
        }
        let cap_usd = caps.session_usd.unwrap_or(cfg.session_usd);
        let used_usd = s.usd - s.base_usd;
        if reason.is_none() && cap_usd > 0.0 && used_usd > cap_usd {
            reason = Some(format!(
                "this session cost ${used_usd:.2} (cap ${cap_usd:.2})"
            ));
        }

        let Some(reason) = reason else {
            if s.state == GuardState::Warned {
                s.state = GuardState::Ok;
                s.reason = None;
                s.since_ms = None;
                events.push(ev(s, "cleared"));
            }
            s.strikes = 0;
            return Verdict::Allow;
        };
        s.strikes += 1;
        s.reason = Some(reason.clone());
        if cfg.mode == GuardMode::Block && s.strikes >= cfg.block_after.max(1) {
            let cooldown = Duration::from_secs(cfg.cooldown_secs.max(1));
            s.state = GuardState::Blocked;
            s.blocked_until = Some(now + cooldown);
            s.blocked_until_ms = Some(ts + cooldown.as_millis() as i64);
            s.since_ms = Some(ts);
            let (t, u) = s.avg();
            s.blocked_requests += 1;
            s.saved_tokens += t;
            s.saved_usd += u;
            totals.blocks += 1;
            totals.blocked_requests += 1;
            totals.saved_tokens += t;
            totals.saved_usd += u;
            events.push(ev(s, "block"));
            return Verdict::Block {
                reason,
                remaining: cooldown,
            };
        }
        if s.state != GuardState::Warned {
            s.state = GuardState::Warned;
            s.since_ms = Some(ts);
            totals.warnings += 1;
            events.push(ev(s, "warn"));
        }
        Verdict::Warn { reason }
    }

    /// Add a finished request's usage to its session.
    pub fn record_usage(&self, session: &str, tokens: u64, usd: f64) {
        let mut inner = self.inner.lock();
        if let Some(s) = inner.sessions.get_mut(session) {
            s.tokens += tokens;
            s.usd += usd;
            s.completed += 1;
        }
    }

    /// Clear warnings/blocks of sessions whose id starts with `id` (≥ 6 chars).
    pub fn resume(&self, id: &str) -> Vec<GuardEvent> {
        let id = id.trim().to_ascii_lowercase();
        if id.len() < 6 {
            return Vec::new();
        }
        let ts = now_ms();
        let mut inner = self.inner.lock();
        let mut out = Vec::new();
        let mut n = 0;
        for (k, s) in inner.sessions.iter_mut() {
            if !k.starts_with(&id) || s.state == GuardState::Ok {
                continue;
            }
            s.rebase();
            n += 1;
            out.push(GuardEvent {
                id: short(k),
                action: "resume",
                reason: None,
                key_name: s.meta.key_name.clone(),
                client: s.meta.client.clone(),
                ts_ms: ts,
                blocked_until_ms: None,
            });
        }
        inner.totals.resumed += n;
        out
    }

    /// Warned or blocked sessions (most recent first) and totals.
    pub fn snapshot(&self, now: Instant) -> (Vec<SessionView>, GuardTotals, usize) {
        let inner = self.inner.lock();
        let mut v: Vec<SessionView> = inner
            .sessions
            .iter()
            .filter(|(_, s)| {
                s.state == GuardState::Warned || s.blocked_until.is_some_and(|u| u > now)
            })
            .map(|(k, s)| SessionView {
                id: short(k),
                state: s.state,
                reason: s.reason.clone(),
                since_ms: s.since_ms,
                blocked_until_ms: s.blocked_until_ms,
                key_id: s.meta.key_id.clone(),
                key_name: s.meta.key_name.clone(),
                client: s.meta.client.clone(),
                model: s.meta.model.clone(),
                first_seen_ms: s.first_seen_ms,
                last_seen_ms: s.last_seen_ms,
                requests: s.requests,
                tokens: s.tokens,
                cost_usd: s.usd,
                requests_last_minute: s
                    .window
                    .iter()
                    .filter(|t| now.duration_since(**t) < MINUTE)
                    .count(),
                blocked_requests: s.blocked_requests,
                saved_tokens: s.saved_tokens,
                saved_usd: s.saved_usd,
            })
            .collect();
        v.sort_by_key(|s| std::cmp::Reverse(s.last_seen_ms));
        (v, inner.totals.clone(), inner.sessions.len())
    }
}

/// HTTP status for a block answer (ADR-015 §1, "Status code").
pub(crate) fn block_status(cfg: BlockStatus, fmt: WireFormat) -> u16 {
    match cfg {
        BlockStatus::TooManyRequests => 429,
        BlockStatus::BadRequest => 400,
        BlockStatus::Auto if fmt == WireFormat::OpenaiResponses => 400,
        BlockStatus::Auto => 429,
    }
}

/// Text of a block answer.
pub(crate) fn block_message(reason: &str, remaining: Duration) -> String {
    format!(
        "9AIHub Runaway Guard stopped this session: {reason}. Resume in the dashboard or wait {}.",
        fmt_wait(remaining)
    )
}

/// Error body in the client's wire format with a distinctive type.
pub(crate) fn block_body(fmt: WireFormat, status: u16, msg: &str) -> Value {
    match fmt {
        WireFormat::OpenaiChat | WireFormat::OpenaiResponses => json!({
            "error": {
                "message": msg,
                "type": "runaway_guard_error",
                "param": null,
                "code": "runaway_guard_blocked",
            }
        }),
        WireFormat::AnthropicMessages => json!({
            "type": "error",
            "error": {"type": "runaway_guard_error", "message": msg},
        }),
        WireFormat::Gemini => json!({
            "error": {
                "code": status,
                "message": msg,
                "status": if status == 429 { "RESOURCE_EXHAUSTED" } else { "FAILED_PRECONDITION" },
                "details": [{
                    "@type": "type.googleapis.com/google.rpc.ErrorInfo",
                    "reason": "RUNAWAY_GUARD",
                    "domain": "9aihub",
                }],
            }
        }),
    }
}

/// Publish guard events on the dashboard bus.
pub(crate) fn publish(st: &AppState, events: Vec<GuardEvent>) {
    for e in events {
        tracing::info!(session = %e.id, action = e.action, reason = ?e.reason, "runaway guard");
        let _ = st.events.send(HubEvent::Guard(Box::new(e)));
    }
}

// ------------------------------------------------------------------ API

/// `GET /api/guard` (owner): config, warned/blocked sessions, totals, shield stats.
pub async fn get(State(st): State<Arc<AppState>>) -> Response {
    let (sessions, totals, tracked) = st.guard.snapshot(Instant::now());
    let (guard, shield) = {
        let c = st.config.read();
        (c.guard.clone(), c.shield.clone())
    };
    Json(json!({
        "config": guard,
        "sessions": sessions,
        "totals": totals,
        "tracked_sessions": tracked,
        "shield": {
            "config": shield,
            "stats": st.shield.stats(),
        },
    }))
    .into_response()
}

/// `POST /api/guard/{id}/resume` (owner, audited).
pub async fn resume(State(st): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let events = st.guard.resume(&id);
    if events.is_empty() {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("no warned or blocked session with id {id}"),
        );
    }
    let n = events.len();
    publish(&st, events);
    Json(json!({ "resumed": n })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(role: Role, content: Vec<ContentPart>) -> Message {
        Message { role, content }
    }

    fn result(id: &str, text: &str) -> ContentPart {
        ContentPart::ToolResult {
            tool_use_id: id.into(),
            content: vec![ContentPart::text(text)],
            is_error: false,
            cache_control: None,
        }
    }

    /// History with `n` identical `ls` calls (unique call ids) and results.
    fn looping(n: usize, result_text: &str) -> ChatRequest {
        let mut messages = vec![msg(Role::User, vec![ContentPart::text("fix the tests")])];
        for i in 0..n {
            let id = format!("call_{i}");
            messages.push(msg(
                Role::Assistant,
                vec![ContentPart::tool_use(&id, "Bash", json!({"command": "ls"}))],
            ));
            messages.push(msg(
                Role::User,
                vec![
                    result(&id, result_text),
                    ContentPart::text(format!("<system-reminder>{i}</system-reminder>")),
                ],
            ));
        }
        ChatRequest {
            model: "hub/balanced".into(),
            messages,
            ..Default::default()
        }
    }

    fn cfg() -> GuardConfig {
        GuardConfig::default()
    }

    fn run(g: &Guard, s: &str, req: &ChatRequest, cfg: &GuardConfig, now: Instant) -> Verdict {
        let mut ev = Vec::new();
        g.check(s, req, GuardMeta::default(), cfg, now, &mut ev)
    }

    #[test]
    fn repetition_counts_identical_trailing_turns() {
        assert_eq!(trailing_repeat(&looping(5, "a b")).unwrap().count, 5);
        let mut r = looping(4, "same");
        // A different result breaks the run.
        r.messages.push(msg(
            Role::Assistant,
            vec![ContentPart::tool_use("x", "Bash", json!({"command": "ls"}))],
        ));
        r.messages
            .push(msg(Role::User, vec![result("x", "changed")]));
        assert_eq!(trailing_repeat(&r).unwrap().count, 1);
        // Different args break it too.
        let mut r = looping(4, "same");
        r.messages.push(msg(
            Role::Assistant,
            vec![ContentPart::tool_use(
                "y",
                "Bash",
                json!({"command": "ls -la"}),
            )],
        ));
        r.messages.push(msg(Role::User, vec![result("y", "same")]));
        assert_eq!(trailing_repeat(&r).unwrap().count, 1);
        // A human message after a text reply breaks a text run.
        let mut t = ChatRequest::default();
        for _ in 0..6 {
            t.messages
                .push(msg(Role::User, vec![ContentPart::text("continue")]));
            t.messages.push(msg(
                Role::Assistant,
                vec![ContentPart::text("I will continue.")],
            ));
        }
        t.messages
            .push(msg(Role::User, vec![ContentPart::text("continue")]));
        let rep = trailing_repeat(&t).unwrap();
        assert_eq!((rep.count, rep.tool), (6, false));
        t.messages.pop();
        t.messages.push(msg(
            Role::User,
            vec![ContentPart::text("now do something else")],
        ));
        assert_eq!(trailing_repeat(&t).unwrap().count, 1);
    }

    #[test]
    fn warns_then_blocks_a_repeating_loop() {
        let g = Guard::default();
        let c = cfg();
        let t0 = Instant::now();
        assert_eq!(run(&g, "s1", &looping(5, "x"), &c, t0), Verdict::Allow);
        assert!(matches!(
            run(&g, "s1", &looping(6, "x"), &c, t0),
            Verdict::Warn { .. }
        ));
        assert!(matches!(
            run(&g, "s1", &looping(7, "x"), &c, t0),
            Verdict::Warn { .. }
        ));
        let v = run(&g, "s1", &looping(8, "x"), &c, t0);
        let Verdict::Block { reason, remaining } = v else {
            panic!("{v:?}")
        };
        assert!(reason.contains("same tool call"));
        assert_eq!(remaining, Duration::from_secs(600));
        // Still blocked, even with a new turn; another session is not affected.
        assert!(matches!(
            run(&g, "s1", &looping(1, "y"), &c, t0),
            Verdict::Block { .. }
        ));
        assert_eq!(run(&g, "s2", &looping(1, "x"), &c, t0), Verdict::Allow);
        let (sessions, totals, _) = g.snapshot(t0);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].state, GuardState::Blocked);
        assert_eq!(
            (totals.warnings, totals.blocks, totals.blocked_requests),
            (1, 1, 2)
        );
    }

    #[test]
    fn breaking_the_loop_resets_strikes_and_warn_mode_never_blocks() {
        let g = Guard::default();
        let c = cfg();
        let t0 = Instant::now();
        assert!(matches!(
            run(&g, "s", &looping(6, "x"), &c, t0),
            Verdict::Warn { .. }
        ));
        assert!(matches!(
            run(&g, "s", &looping(7, "x"), &c, t0),
            Verdict::Warn { .. }
        ));
        assert_eq!(run(&g, "s", &looping(1, "new"), &c, t0), Verdict::Allow);
        assert!(matches!(
            run(&g, "s", &looping(6, "x"), &c, t0),
            Verdict::Warn { .. }
        ));
        let w = GuardConfig {
            mode: GuardMode::Warn,
            ..cfg()
        };
        for n in 6..20 {
            assert!(matches!(
                run(&g, "w", &looping(n, "x"), &w, t0),
                Verdict::Warn { .. }
            ));
        }
        let off = GuardConfig {
            mode: GuardMode::Off,
            ..cfg()
        };
        assert_eq!(run(&g, "o", &looping(30, "x"), &off, t0), Verdict::Allow);
    }

    #[test]
    fn velocity_and_caps() {
        let g = Guard::default();
        let c = GuardConfig {
            max_rpm: 5,
            block_after: 2,
            ..cfg()
        };
        let t0 = Instant::now();
        let r = looping(1, "x");
        for i in 0..5 {
            assert_eq!(
                run(&g, "v", &r, &c, t0 + Duration::from_secs(i)),
                Verdict::Allow
            );
        }
        let Verdict::Warn { reason } = run(&g, "v", &r, &c, t0 + Duration::from_secs(6)) else {
            panic!()
        };
        assert!(reason.contains("more than 5 requests"));
        assert!(matches!(
            run(&g, "v", &r, &c, t0 + Duration::from_secs(7)),
            Verdict::Block { .. }
        ));

        // Token and USD caps, with a per-key override.
        let c = cfg();
        assert_eq!(run(&g, "t", &r, &c, t0), Verdict::Allow);
        g.record_usage("t", 50_000_001, 1.0);
        let Verdict::Warn { reason } = run(&g, "t", &r, &c, t0) else {
            panic!()
        };
        assert!(reason.contains("50.0M tokens"), "{reason}");
        let mut ev = Vec::new();
        let caps = Caps {
            session_tokens: Some(100_000_000),
            session_usd: Some(0.5),
        };
        let v = g.check(
            "t",
            &r,
            GuardMeta {
                caps,
                ..Default::default()
            },
            &c,
            t0,
            &mut ev,
        );
        let Verdict::Warn { reason } = v else {
            panic!()
        };
        assert!(reason.contains("cost $1.00 (cap $0.50)"), "{reason}");
        let caps = Caps {
            session_tokens: Some(100_000_000),
            session_usd: Some(5.0),
        };
        assert_eq!(
            g.check(
                "t",
                &r,
                GuardMeta {
                    caps,
                    ..Default::default()
                },
                &c,
                t0,
                &mut ev
            ),
            Verdict::Allow
        );
    }

    #[test]
    fn resume_and_expiry_rebase_the_session() {
        let g = Guard::default();
        let c = GuardConfig {
            block_after: 1,
            cooldown_secs: 60,
            ..cfg()
        };
        let t0 = Instant::now();
        let id = "abcdef0123456789abcdef0123456789";
        assert!(matches!(
            run(&g, id, &looping(6, "x"), &c, t0),
            Verdict::Block { .. }
        ));
        assert!(g.resume("abc").is_empty(), "too short an id");
        assert_eq!(g.resume("abcdef012345").len(), 1);
        // The same history does not re-trigger; six more identical turns do.
        assert_eq!(run(&g, id, &looping(7, "x"), &c, t0), Verdict::Allow);
        assert_eq!(run(&g, id, &looping(11, "x"), &c, t0), Verdict::Allow);
        assert!(matches!(
            run(&g, id, &looping(12, "x"), &c, t0),
            Verdict::Block { .. }
        ));
        // Expiry after the cooldown has the same effect.
        let later = t0 + Duration::from_secs(61);
        assert_eq!(run(&g, id, &looping(13, "x"), &c, later), Verdict::Allow);
        assert!(g.snapshot(later).0.is_empty());
        assert_eq!(g.snapshot(later).1.resumed, 1);
    }

    #[test]
    fn saved_estimate_and_eviction() {
        let g = Guard::default();
        let c = GuardConfig {
            block_after: 1,
            max_sessions: 3,
            ..cfg()
        };
        let t0 = Instant::now();
        assert_eq!(run(&g, "a", &looping(1, "x"), &c, t0), Verdict::Allow);
        g.record_usage("a", 10_000, 0.02);
        assert!(matches!(
            run(&g, "a", &looping(6, "x"), &c, t0),
            Verdict::Block { .. }
        ));
        assert!(matches!(
            run(&g, "a", &looping(7, "x"), &c, t0),
            Verdict::Block { .. }
        ));
        let (_, totals, _) = g.snapshot(t0);
        assert_eq!(totals.saved_tokens, 20_000);
        assert!((totals.saved_usd - 0.04).abs() < 1e-9);
        for (i, s) in ["b", "c", "d", "e"].iter().enumerate() {
            run(
                &g,
                s,
                &looping(1, "x"),
                &c,
                t0 + Duration::from_secs(i as u64 + 1),
            );
        }
        let (_, _, tracked) = g.snapshot(t0);
        assert!(tracked <= 3);
        // The blocked session survives eviction.
        assert!(matches!(
            run(&g, "a", &looping(1, "x"), &c, t0 + Duration::from_secs(9)),
            Verdict::Block { .. }
        ));
    }

    #[test]
    fn block_errors_in_every_wire_format() {
        let msg = block_message("loop", Duration::from_secs(600));
        assert_eq!(
            msg,
            "9AIHub Runaway Guard stopped this session: loop. Resume in the dashboard or wait 10 min."
        );
        assert_eq!(
            block_status(BlockStatus::Auto, WireFormat::AnthropicMessages),
            429
        );
        assert_eq!(block_status(BlockStatus::Auto, WireFormat::OpenaiChat), 429);
        assert_eq!(
            block_status(BlockStatus::Auto, WireFormat::OpenaiResponses),
            400
        );
        assert_eq!(
            block_status(BlockStatus::TooManyRequests, WireFormat::OpenaiResponses),
            429
        );
        assert_eq!(
            block_status(BlockStatus::BadRequest, WireFormat::OpenaiChat),
            400
        );
        let o = block_body(WireFormat::OpenaiChat, 429, &msg);
        assert_eq!(o["error"]["type"], "runaway_guard_error");
        assert_eq!(o["error"]["code"], "runaway_guard_blocked");
        assert_eq!(o["error"]["message"], msg);
        let r = block_body(WireFormat::OpenaiResponses, 400, &msg);
        assert_eq!(r["error"]["type"], "runaway_guard_error");
        let a = block_body(WireFormat::AnthropicMessages, 429, &msg);
        assert_eq!(a["type"], "error");
        assert_eq!(a["error"]["type"], "runaway_guard_error");
        let g = block_body(WireFormat::Gemini, 429, &msg);
        assert_eq!(g["error"]["status"], "RESOURCE_EXHAUSTED");
        assert_eq!(g["error"]["details"][0]["reason"], "RUNAWAY_GUARD");
        assert_eq!(fmt_wait(Duration::from_millis(61_500)), "1 min 2s");
    }
}
