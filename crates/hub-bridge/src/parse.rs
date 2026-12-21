//! Vendor JSONL stream → IR [`StreamEvent`]s.
//!
//! Formats (verified 2026-12-21):
//! - Claude Code `--output-format stream-json --verbose --include-partial-messages`:
//!   https://code.claude.com/docs/en/headless ("Stream responses", "Handle API retries") and
//!   the Agent SDK message types (`system`/`init`, `stream_event` wrapping raw Messages API
//!   events, `assistant`, `user`, `result` with `is_error`, `result`, `usage`).
//! - Codex `exec --json`: `ThreadEvent` in
//!   https://github.com/openai/codex/blob/main/codex-rs/exec/src/exec_events.rs
//!   (`thread.started`, `turn.started`, `item.started|updated|completed` with
//!   `item.type = "agent_message"`, `turn.completed {usage}`, `turn.failed {error}`, `error`).
//! - Gemini CLI `--output-format stream-json`: `JsonStreamEvent` in
//!   https://github.com/google-gemini/gemini-cli/blob/main/packages/core/src/output/types.ts
//!   (`init`, `message {role, content, delta}`, `tool_use`, `tool_result`,
//!   `error {severity, message}`, `result {status, error, stats}`).
//!
//! Unknown event types and non-JSON lines are ignored.

use std::collections::HashMap;

use hub_ir::{StopReason, StreamEvent, Usage};
use serde_json::Value;

use crate::{BridgeError, FailKind, Vendor};

/// Phrases that mean "the subscription's usage or rate limit is exhausted".
const LIMIT_PHRASES: &[&str] = &[
    "usage limit",
    "rate limit",
    "rate_limit",
    "session limit",
    "weekly limit",
    "opus limit",
    "sonnet limit",
    "limit reached",
    "hit your limit",
    "quota",
    "resource_exhausted",
    "resource exhausted",
    "too many requests",
    "429",
    "spend limit",
    "credit balance is too low",
    "usage credits required",
];

/// Phrases that mean "the CLI is not signed in / its login is invalid".
const AUTH_PHRASES: &[&str] = &[
    "not logged in",
    "please run /login",
    "run /login",
    "login expired",
    "log in",
    "login required",
    "sign in again",
    "authentication",
    "authenticate",
    "unauthenticated",
    "unauthorized",
    "401",
    "invalid api key",
    "oauth token",
    "token has expired",
    "token expired",
    "auth method",
    "codex login",
    "account does not have access",
    "account_on_hold",
    "billing_error",
];

/// Classify a CLI error text. Usage limits win over auth wording ("…limit… /login").
pub fn classify_text(text: &str) -> FailKind {
    let t = text.to_ascii_lowercase();
    if LIMIT_PHRASES.iter().any(|p| t.contains(p)) {
        FailKind::RateLimit
    } else if AUTH_PHRASES.iter().any(|p| t.contains(p)) {
        FailKind::Credential
    } else {
        FailKind::Transient
    }
}

type Out = Vec<Result<StreamEvent, BridgeError>>;

/// Incremental parser for one CLI run.
#[derive(Debug)]
pub struct Parser {
    vendor: Vendor,
    model: String,
    started: bool,
    text_open: bool,
    /// Text was emitted at least once.
    any_text: bool,
    /// A new assistant message started after text was emitted: separate it.
    need_sep: bool,
    terminal: bool,
    failed: bool,
    /// Claude: `stream_event` deltas seen, so full `assistant` messages are duplicates.
    claude_partial: bool,
    /// Codex: characters already emitted per agent_message item id.
    codex_items: HashMap<String, usize>,
    /// Last non-fatal error text (Codex `error`, Gemini `error`), used if the run fails.
    last_error: Option<String>,
}

fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

impl Parser {
    /// `model` is the requested model (shown in `Start` until the CLI reports its own).
    pub fn new(vendor: Vendor, model: &str) -> Self {
        Self {
            vendor,
            model: model.to_string(),
            started: false,
            text_open: false,
            any_text: false,
            need_sep: false,
            terminal: false,
            failed: false,
            claude_partial: false,
            codex_items: HashMap::new(),
            last_error: None,
        }
    }

    /// A terminal success event was seen (`Stop` emitted).
    pub fn saw_terminal(&self) -> bool {
        self.terminal
    }

    /// Any assistant text was emitted.
    pub fn saw_text(&self) -> bool {
        self.any_text
    }

    /// The last non-fatal error text the CLI reported, if any.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn start(&mut self, out: &mut Out, id: Option<&str>) {
        if !self.started {
            self.started = true;
            out.push(Ok(StreamEvent::Start {
                id: id
                    .filter(|i| !i.is_empty())
                    .map(|i| format!("bridge_{i}"))
                    .unwrap_or_else(|| format!("bridge_{}", self.vendor.as_str())),
                model: self.model.clone(),
            }));
        }
    }

    fn text(&mut self, out: &mut Out, text: &str) {
        if text.is_empty() {
            return;
        }
        self.start(out, None);
        if !self.text_open {
            self.text_open = true;
            out.push(Ok(StreamEvent::TextStart { index: 0 }));
        }
        let mut t = String::new();
        if self.need_sep && self.any_text {
            t.push_str("\n\n");
        }
        self.need_sep = false;
        t.push_str(text);
        self.any_text = true;
        out.push(Ok(StreamEvent::TextDelta { index: 0, text: t }));
    }

    fn finish_ok(&mut self, out: &mut Out, usage: Option<Usage>) {
        self.start(out, None);
        if self.text_open {
            self.text_open = false;
            out.push(Ok(StreamEvent::BlockStop { index: 0 }));
        }
        if let Some(u) = usage {
            out.push(Ok(StreamEvent::Usage { usage: u }));
        }
        out.push(Ok(StreamEvent::Stop {
            stop_reason: StopReason::EndTurn,
        }));
        self.terminal = true;
    }

    fn fail(&mut self, out: &mut Out, kind: FailKind, message: &str) {
        self.failed = true;
        let message = message.trim();
        let message = if message.is_empty() {
            "the CLI reported an error"
        } else {
            message
        };
        let snippet: String = message.chars().take(500).collect();
        out.push(Err(BridgeError::new(kind, snippet)));
    }

    /// Feed one stdout line.
    pub fn feed_line(&mut self, line: &str) -> Out {
        let mut out = Vec::new();
        if self.terminal || self.failed {
            return out;
        }
        let line = line.trim();
        if !line.starts_with('{') {
            return out;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return out;
        };
        match self.vendor {
            Vendor::Claude => self.claude(&v, &mut out),
            Vendor::Codex => self.codex(&v, &mut out),
            Vendor::Gemini => self.gemini(&v, &mut out),
        }
        out
    }

    fn claude(&mut self, v: &Value, out: &mut Out) {
        match s(v, "type").unwrap_or("") {
            "system" => match s(v, "subtype").unwrap_or("") {
                "init" => {
                    if let Some(m) = s(v, "model") {
                        self.model = m.to_string();
                    }
                    self.start(out, s(v, "session_id"));
                }
                // Fail fast (before any text) instead of letting the CLI wait out a
                // usage limit or retry a rejected login.
                "api_retry" if !self.any_text => {
                    let cat = s(v, "error").unwrap_or("");
                    let kind = match cat {
                        "rate_limit" => Some(FailKind::RateLimit),
                        "authentication_failed"
                        | "oauth_org_not_allowed"
                        | "account_on_hold"
                        | "billing_error" => Some(FailKind::Credential),
                        _ => None,
                    };
                    if let Some(k) = kind {
                        let status = v
                            .get("error_status")
                            .and_then(Value::as_u64)
                            .map(|s| format!(" (HTTP {s})"))
                            .unwrap_or_default();
                        self.fail(out, k, &format!("Claude Code API error: {cat}{status}"));
                    }
                }
                _ => {}
            },
            "stream_event" => {
                let Some(ev) = v.get("event") else { return };
                match s(ev, "type").unwrap_or("") {
                    "message_start" => self.need_sep = true,
                    "content_block_delta" => {
                        let d = ev.get("delta").unwrap_or(&Value::Null);
                        if s(d, "type") == Some("text_delta") {
                            self.claude_partial = true;
                            if let Some(t) = s(d, "text") {
                                self.text(out, t);
                            }
                        }
                    }
                    _ => {}
                }
            }
            "assistant" if !self.claude_partial => {
                // Older CLIs / no partial messages: whole assistant messages.
                let msg = v.get("message").unwrap_or(&Value::Null);
                if v.get("parent_tool_use_id").is_some_and(|p| !p.is_null()) {
                    return;
                }
                let texts: Vec<&str> = msg
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter(|b| s(b, "type") == Some("text"))
                            .filter_map(|b| s(b, "text"))
                            .collect()
                    })
                    .unwrap_or_default();
                if !texts.is_empty() {
                    self.need_sep = true;
                    self.text(out, &texts.concat());
                }
            }
            "result" => {
                let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false)
                    || s(v, "subtype").is_some_and(|st| st != "success");
                let result = s(v, "result").unwrap_or("");
                if is_error {
                    let msg = if result.is_empty() {
                        let errs = v
                            .get("errors")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join("; ")
                            })
                            .unwrap_or_default();
                        if errs.is_empty() {
                            format!("Claude Code: {}", s(v, "subtype").unwrap_or("error"))
                        } else {
                            errs
                        }
                    } else {
                        result.to_string()
                    };
                    self.fail(out, classify_text(&msg), &msg);
                    return;
                }
                if !self.any_text {
                    self.text(out, result);
                }
                let usage = v.get("usage").map(|uv| Usage {
                    input_tokens: u(uv, "input_tokens"),
                    output_tokens: u(uv, "output_tokens"),
                    cache_read_tokens: u(uv, "cache_read_input_tokens"),
                    cache_write_tokens: u(uv, "cache_creation_input_tokens"),
                });
                self.finish_ok(out, usage);
            }
            _ => {}
        }
    }

    fn codex(&mut self, v: &Value, out: &mut Out) {
        match s(v, "type").unwrap_or("") {
            "thread.started" => self.start(out, s(v, "thread_id")),
            "item.started" | "item.updated" | "item.completed" => {
                let item = v.get("item").unwrap_or(&Value::Null);
                match s(item, "type") {
                    Some("agent_message") => {
                        let id = s(item, "id").unwrap_or("").to_string();
                        let text = s(item, "text").unwrap_or("");
                        let done = self.codex_items.get(&id).copied();
                        if done.is_none() {
                            self.need_sep = true;
                        }
                        let done = done.unwrap_or(0);
                        if let Some(rest) = text.get(done..) {
                            self.text(out, rest);
                            self.codex_items.insert(id, text.len());
                        }
                    }
                    Some("error") => {
                        if let Some(m) = s(item, "message") {
                            self.last_error = Some(m.to_string());
                        }
                    }
                    _ => {}
                }
            }
            "turn.completed" => {
                let uv = v.get("usage").unwrap_or(&Value::Null);
                // OpenAI convention: input_tokens includes cached input.
                let cached = u(uv, "cached_input_tokens");
                let usage = Usage {
                    input_tokens: u(uv, "input_tokens").saturating_sub(cached),
                    output_tokens: u(uv, "output_tokens"),
                    cache_read_tokens: cached,
                    cache_write_tokens: u(uv, "cache_write_input_tokens"),
                };
                self.finish_ok(out, Some(usage));
            }
            "turn.failed" => {
                let msg = v
                    .get("error")
                    .and_then(|e| s(e, "message"))
                    .map(str::to_string)
                    .or_else(|| self.last_error.clone())
                    .unwrap_or_else(|| "Codex: turn failed".into());
                self.fail(out, classify_text(&msg), &msg);
            }
            // Non-fatal by itself (Codex keeps running); a `turn.failed` follows if fatal.
            "error" => {
                if let Some(m) = s(v, "message") {
                    self.last_error = Some(m.to_string());
                }
            }
            _ => {}
        }
    }

    fn gemini(&mut self, v: &Value, out: &mut Out) {
        match s(v, "type").unwrap_or("") {
            "init" => {
                if let Some(m) = s(v, "model") {
                    self.model = m.to_string();
                }
                self.start(out, s(v, "session_id"));
            }
            "message" if s(v, "role") == Some("assistant") => {
                if let Some(t) = s(v, "content") {
                    if !v.get("delta").and_then(Value::as_bool).unwrap_or(false) {
                        self.need_sep = true;
                    }
                    self.text(out, t);
                }
            }
            "error" => {
                if let Some(m) = s(v, "message") {
                    self.last_error = Some(m.to_string());
                }
            }
            "result" => {
                if s(v, "status") == Some("error") {
                    let msg = v
                        .get("error")
                        .and_then(|e| s(e, "message"))
                        .map(str::to_string)
                        .or_else(|| self.last_error.clone())
                        .unwrap_or_else(|| "Gemini CLI: request failed".into());
                    self.fail(out, classify_text(&msg), &msg);
                    return;
                }
                let usage = v.get("stats").map(|st| {
                    let cached = u(st, "cached");
                    let input = if st.get("input").is_some() {
                        u(st, "input")
                    } else {
                        u(st, "input_tokens").saturating_sub(cached)
                    };
                    Usage {
                        input_tokens: input,
                        output_tokens: u(st, "output_tokens"),
                        cache_read_tokens: cached,
                        cache_write_tokens: 0,
                    }
                });
                self.finish_ok(out, usage);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_limits_before_auth() {
        assert_eq!(
            classify_text("Claude AI usage limit reached|1767225600"),
            FailKind::RateLimit
        );
        assert_eq!(
            classify_text("You've hit your session limit · resets 3pm. /login to switch"),
            FailKind::RateLimit
        );
        assert_eq!(
            classify_text("Not logged in · Please run /login"),
            FailKind::Credential
        );
        assert_eq!(
            classify_text("Invalid API key · Fix external API key"),
            FailKind::Credential
        );
        assert_eq!(
            classify_text("[API Error: Quota exceeded for quota metric]"),
            FailKind::RateLimit
        );
        assert_eq!(classify_text("segfault"), FailKind::Transient);
    }

    #[test]
    fn after_terminal_lines_are_ignored() {
        let mut p = Parser::new(Vendor::Gemini, "default");
        let a = p.feed_line(r#"{"type":"result","status":"success","stats":{"input_tokens":3,"output_tokens":1,"cached":0,"input":3}}"#);
        assert!(p.saw_terminal());
        assert!(matches!(a.last(), Some(Ok(StreamEvent::Stop { .. }))));
        assert!(p
            .feed_line(r#"{"type":"message","role":"assistant","content":"late","delta":true}"#)
            .is_empty());
        assert!(p.feed_line("not json").is_empty());
    }
}
