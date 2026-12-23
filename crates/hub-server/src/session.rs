//! Session key for routing stickiness (ADR-014). Only a SHA-256 digest leaves this
//! module; no prompt text or client id is stored.
//!
//! Signals, first match wins (sources in ADR-014):
//! - `x-claude-code-session-id` (+ `x-claude-code-agent-id`): Claude Code, documented in
//!   its gateway protocol guide (code.claude.com/docs/en/llm-gateway-protocol).
//! - `session-id` / `session_id` header: Codex CLI (sends its session id; also used as
//!   `prompt_cache_key`, codex-rs `core/src/client.rs`).
//! - body `prompt_cache_key`: OpenAI prompt caching ("keys influence routing").
//! - `x-session-id`, `x-session-affinity`: generic gateway conventions (heuristic).
//! - otherwise a fingerprint of the conversation start: system prompt and first user
//!   message (first 4 KiB each), plus `metadata.user_id` / `user` when sent (heuristic).

use axum::http::HeaderMap;
use hub_ir::{ChatRequest, ContentPart, Role};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Longest slice of the system prompt / first user message that goes into the hash.
const PREFIX_BYTES: usize = 4096;
/// Longest accepted explicit session id.
const MAX_ID_CHARS: usize = 256;

/// Header names that carry an explicit session id, in priority order.
const SESSION_HEADERS: &[&str] = &[
    "x-claude-code-session-id",
    "session-id",
    "session_id",
    "x-session-id",
    "x-session-affinity",
];

/// Which signal produced the key (for logs and tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Header(&'static str),
    PromptCacheKey,
    Fingerprint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionKey {
    pub hash: String,
    pub source: Source,
}

fn header<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= MAX_ID_CHARS)
}

fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn text_of(parts: &[ContentPart]) -> String {
    let mut out = String::new();
    for p in parts {
        match p {
            ContentPart::Text { text, .. } => out.push_str(text),
            ContentPart::ToolResult { content, .. } => out.push_str(&text_of(content)),
            _ => {}
        }
        if out.len() >= PREFIX_BYTES {
            break;
        }
    }
    out
}

/// Derive the session key. `scope` separates callers (hub key id, or `owner`).
pub(crate) fn session_key(scope: &str, headers: &HeaderMap, req: &ChatRequest) -> SessionKey {
    let mut h = Sha256::new();
    let mut field = |label: &str, v: &str| {
        h.update(label.as_bytes());
        h.update((v.len() as u64).to_le_bytes());
        h.update(v.as_bytes());
    };
    field("scope", scope);
    field("model", &req.model.to_ascii_lowercase());

    let explicit = SESSION_HEADERS
        .iter()
        .find_map(|n| header(headers, n).map(|v| (*n, v)));
    let source = if let Some((name, v)) = explicit {
        field("header", name);
        field("id", v);
        if name == "x-claude-code-session-id" {
            // Subagents share the session id but have their own prompt and model.
            if let Some(agent) = header(headers, "x-claude-code-agent-id") {
                field("agent", agent);
            }
        }
        Source::Header(name)
    } else if let Some(k) = req
        .extra
        .get("prompt_cache_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|k| !k.is_empty() && k.chars().count() <= MAX_ID_CHARS)
    {
        field("prompt_cache_key", k);
        Source::PromptCacheKey
    } else {
        let system = text_of(&req.system);
        field("system", cut(&system, PREFIX_BYTES));
        let first_user = req
            .messages
            .iter()
            .find(|m| m.role == Role::User)
            .map(|m| text_of(&m.content))
            .unwrap_or_default();
        field("first_user", cut(&first_user, PREFIX_BYTES));
        let user = req
            .extra
            .get("metadata")
            .and_then(|m| m.get("user_id"))
            .or_else(|| req.extra.get("user"))
            .and_then(Value::as_str)
            .unwrap_or("");
        field("user", cut(user, MAX_ID_CHARS * 4));
        Source::Fingerprint
    };
    let digest = h.finalize();
    SessionKey {
        hash: digest[..16].iter().map(|b| format!("{b:02x}")).collect(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_ir::Message;
    use serde_json::json;

    fn req(system: &str, msgs: &[(&str, Role)]) -> ChatRequest {
        ChatRequest {
            model: "hub/balanced".into(),
            system: if system.is_empty() {
                vec![]
            } else {
                vec![ContentPart::text(system)]
            },
            messages: msgs
                .iter()
                .map(|(t, r)| Message {
                    role: *r,
                    content: vec![ContentPart::text(*t)],
                })
                .collect(),
            ..Default::default()
        }
    }

    fn hdrs(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                v.parse().unwrap(),
            );
        }
        h
    }

    #[test]
    fn fingerprint_is_stable_across_turns_and_differs_between_conversations() {
        let t1 = req("You are helpful", &[("fix the bug", Role::User)]);
        let t2 = req(
            "You are helpful",
            &[
                ("fix the bug", Role::User),
                ("done", Role::Assistant),
                ("now add tests", Role::User),
            ],
        );
        let other = req("You are helpful", &[("write a poem", Role::User)]);
        let h = HeaderMap::new();
        let k1 = session_key("owner", &h, &t1);
        assert_eq!(k1.source, Source::Fingerprint);
        assert_eq!(k1, session_key("owner", &h, &t2));
        assert_ne!(k1, session_key("owner", &h, &other));
        // Other callers and other requested models never share a session.
        assert_ne!(k1, session_key("key-1", &h, &t1));
        let mut m = t1.clone();
        m.model = "hub/cheap".into();
        assert_ne!(k1, session_key("owner", &h, &m));
        assert_eq!(k1.hash.len(), 32);
        assert!(!k1.hash.contains("bug"));
    }

    #[test]
    fn claude_code_header_wins_and_separates_subagents() {
        let a = req("sys A", &[("hello", Role::User)]);
        let b = req("sys B", &[("other", Role::User)]);
        let h = hdrs(&[("x-claude-code-session-id", "abc-123")]);
        let ka = session_key("owner", &h, &a);
        assert_eq!(ka.source, Source::Header("x-claude-code-session-id"));
        assert_eq!(ka, session_key("owner", &h, &b), "prompt does not matter");
        let sub = hdrs(&[
            ("x-claude-code-session-id", "abc-123"),
            ("x-claude-code-agent-id", "agent-7"),
        ]);
        assert_ne!(ka, session_key("owner", &sub, &a));
        let other = hdrs(&[("x-claude-code-session-id", "zzz")]);
        assert_ne!(ka, session_key("owner", &other, &a));
    }

    #[test]
    fn codex_header_prompt_cache_key_and_user_fields() {
        let r = req("sys", &[("hi", Role::User)]);
        let k = session_key("owner", &hdrs(&[("session_id", "s-1")]), &r);
        assert_eq!(k.source, Source::Header("session_id"));
        let k = session_key("owner", &hdrs(&[("session-id", "s-1")]), &r);
        assert_eq!(k.source, Source::Header("session-id"));

        let mut p = r.clone();
        p.extra.insert("prompt_cache_key".into(), json!("thread-9"));
        let kp = session_key("owner", &HeaderMap::new(), &p);
        assert_eq!(kp.source, Source::PromptCacheKey);

        // metadata.user_id / user only refine the fingerprint.
        let mut u1 = r.clone();
        u1.extra
            .insert("metadata".into(), json!({"user_id": "user_a"}));
        let mut u2 = r.clone();
        u2.extra
            .insert("metadata".into(), json!({"user_id": "user_b"}));
        let k1 = session_key("owner", &HeaderMap::new(), &u1);
        assert_eq!(k1.source, Source::Fingerprint);
        assert_ne!(k1, session_key("owner", &HeaderMap::new(), &u2));
        // An over-long id is ignored.
        let long = "x".repeat(MAX_ID_CHARS + 1);
        let k = session_key("owner", &hdrs(&[("x-session-id", &long)]), &r);
        assert_eq!(k.source, Source::Fingerprint);
    }
}
