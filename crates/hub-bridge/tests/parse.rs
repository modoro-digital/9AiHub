//! Vendor stream fixtures → IR events (recorded from the documented schemas; see
//! `src/parse.rs` for the sources).

use hub_bridge::{FailKind, Parser, Vendor};
use hub_ir::{StopReason, StreamEvent, Usage};

fn fixture(path: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{path}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("fixture")
}

/// (text, usage, stop?, error)
fn run(vendor: Vendor, path: &str) -> (String, Option<Usage>, bool, Option<(FailKind, String)>) {
    let mut p = Parser::new(vendor, "default");
    let mut text = String::new();
    let mut usage = None;
    let mut stop = false;
    let mut err = None;
    let mut started = false;
    for line in fixture(path).lines() {
        for item in p.feed_line(line) {
            match item {
                Ok(StreamEvent::Start { .. }) => started = true,
                Ok(StreamEvent::TextDelta { text: t, index }) => {
                    assert!(started, "Start precedes text");
                    assert_eq!(index, 0);
                    text.push_str(&t);
                }
                Ok(StreamEvent::Usage { usage: u }) => usage = Some(u),
                Ok(StreamEvent::Stop { stop_reason }) => {
                    assert_eq!(stop_reason, StopReason::EndTurn);
                    stop = true;
                }
                Ok(_) => {}
                Err(e) => err = Some((e.kind, e.message)),
            }
        }
    }
    assert_eq!(stop, p.saw_terminal());
    (text, usage, stop, err)
}

#[test]
fn claude_stream_json_with_partial_messages() {
    let (text, usage, stop, err) = run(Vendor::Claude, "claude/success.jsonl");
    assert_eq!(
        text, "Hello from Claude",
        "full assistant message is not duplicated"
    );
    assert!(stop);
    assert!(err.is_none());
    assert_eq!(
        usage,
        Some(Usage {
            input_tokens: 12,
            output_tokens: 5,
            cache_read_tokens: 2000,
            cache_write_tokens: 100,
        })
    );
}

#[test]
fn claude_without_partial_messages_uses_assistant_blocks() {
    let (text, usage, stop, _) = run(Vendor::Claude, "claude/no_partial.jsonl");
    assert_eq!(text, "Whole message");
    assert!(stop);
    assert_eq!(usage.map(|u| u.output_tokens), Some(2));
}

#[test]
fn claude_errors_map_to_credential_and_rate_limit() {
    let (_, _, stop, err) = run(Vendor::Claude, "claude/not_logged_in.jsonl");
    assert!(!stop);
    let (kind, msg) = err.expect("error");
    assert_eq!(kind, FailKind::Credential);
    assert!(msg.contains("Not logged in"));

    let (_, _, _, err) = run(Vendor::Claude, "claude/usage_limit.jsonl");
    assert_eq!(err.map(|e| e.0), Some(FailKind::RateLimit));

    // A 429 retry fails fast instead of waiting out the limit.
    let (_, _, _, err) = run(Vendor::Claude, "claude/api_retry_rate_limit.jsonl");
    assert_eq!(err.map(|e| e.0), Some(FailKind::RateLimit));
}

#[test]
fn codex_exec_json() {
    let (text, usage, stop, err) = run(Vendor::Codex, "codex/success.jsonl");
    assert_eq!(text, "Hello from Codex", "reasoning items are not emitted");
    assert!(stop);
    assert!(err.is_none());
    assert_eq!(
        usage,
        Some(Usage {
            input_tokens: 24763 - 24448,
            output_tokens: 122,
            cache_read_tokens: 24448,
            cache_write_tokens: 0,
        })
    );
    let (_, _, _, err) = run(Vendor::Codex, "codex/usage_limit.jsonl");
    assert_eq!(err.map(|e| e.0), Some(FailKind::RateLimit));
    let (_, _, _, err) = run(Vendor::Codex, "codex/unauthorized.jsonl");
    assert_eq!(err.map(|e| e.0), Some(FailKind::Credential));
}

#[test]
fn codex_growing_agent_message_emits_only_the_suffix() {
    let mut p = Parser::new(Vendor::Codex, "default");
    let mut text = String::new();
    for l in [
        r#"{"type":"item.started","item":{"id":"m","type":"agent_message","text":"Hel"}}"#,
        r#"{"type":"item.updated","item":{"id":"m","type":"agent_message","text":"Hello"}}"#,
        r#"{"type":"item.completed","item":{"id":"m","type":"agent_message","text":"Hello!"}}"#,
        r#"{"type":"item.completed","item":{"id":"n","type":"agent_message","text":"Second"}}"#,
    ] {
        for e in p.feed_line(l) {
            if let Ok(StreamEvent::TextDelta { text: t, .. }) = e {
                text.push_str(&t);
            }
        }
    }
    assert_eq!(text, "Hello!\n\nSecond");
}

#[test]
fn gemini_stream_json() {
    let (text, usage, stop, err) = run(Vendor::Gemini, "gemini/success.jsonl");
    assert_eq!(text, "Hello from Gemini", "user echo is not emitted");
    assert!(stop);
    assert!(err.is_none());
    assert_eq!(
        usage,
        Some(Usage {
            input_tokens: 100,
            output_tokens: 10,
            cache_read_tokens: 20,
            cache_write_tokens: 0,
        })
    );
    let (_, _, stop, err) = run(Vendor::Gemini, "gemini/quota.jsonl");
    assert!(!stop);
    assert_eq!(err.map(|e| e.0), Some(FailKind::RateLimit));
}
