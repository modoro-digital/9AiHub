mod common;

use common::{assert_json_golden, load_json};
use hub_ir::{ChatResponse, ContentPart, StopReason, Usage, WireFormat};
use hub_translate::{decode_response, encode_error, encode_response, TranslateError};
use pretty_assertions::assert_eq;
use serde_json::json;

const OA: WireFormat = WireFormat::OpenaiChat;
const AN: WireFormat = WireFormat::AnthropicMessages;
const GE: WireFormat = WireFormat::Gemini;

fn check_all(upstream: WireFormat, name: &str) -> ChatResponse {
    let body = load_json(&format!("responses/{name}.json"));
    let ir = decode_response(upstream, &body).unwrap();
    assert_json_golden(
        &format!("responses/{name}.ir.golden.json"),
        &serde_json::to_value(&ir).unwrap(),
    );
    for (fmt, suffix) in [(OA, "openai"), (AN, "anthropic"), (GE, "gemini")] {
        let out = encode_response(fmt, &ir);
        assert_json_golden(&format!("responses/{name}.to_{suffix}.golden.json"), &out);
    }
    ir
}

#[test]
fn golden_openai_tools_response() {
    let ir = check_all(OA, "openai_tools");
    assert_eq!(ir.stop_reason, StopReason::ToolUse);
    assert_eq!(
        ir.usage,
        Usage {
            input_tokens: 176,
            output_tokens: 45,
            cache_read_tokens: 1024,
            cache_write_tokens: 0
        }
    );
}

#[test]
fn golden_anthropic_thinking_response() {
    let ir = check_all(AN, "anthropic_thinking");
    // redacted_thinking is kept for Anthropic clients (dropped for others).
    assert_eq!(ir.content.len(), 3);
    assert_eq!(
        ir.content[1],
        ContentPart::RedactedThinking { data: "abc".into() }
    );
    for fmt in [OA, GE] {
        let out = encode_response(fmt, &ir).to_string();
        assert!(!out.contains("redacted"), "{fmt:?}: {out}");
    }
    assert_eq!(
        ir.usage,
        Usage {
            input_tokens: 50,
            output_tokens: 80,
            cache_read_tokens: 3000,
            cache_write_tokens: 200
        }
    );
}

#[test]
fn golden_gemini_function_response() {
    let ir = check_all(GE, "gemini_function");
    // Gemini says STOP even with a function call.
    assert_eq!(ir.stop_reason, StopReason::ToolUse);
    match &ir.content[2] {
        ContentPart::ToolUse {
            id, name, input, ..
        } => {
            assert!(id.starts_with("call_"));
            assert_eq!(name, "get_weather");
            assert_eq!(input, &json!({"city": "Hanoi", "unit": "c"}));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(
        ir.usage,
        Usage {
            input_tokens: 200,
            output_tokens: 32,
            cache_read_tokens: 100,
            cache_write_tokens: 0
        }
    );
}

#[test]
fn finish_reason_mappings() {
    for (fr, want) in [
        ("stop", StopReason::EndTurn),
        ("length", StopReason::MaxTokens),
        ("tool_calls", StopReason::ToolUse),
        ("content_filter", StopReason::ContentFilter),
    ] {
        let body = json!({"id": "x", "model": "m", "choices": [{"message": {"content": "hi"}, "finish_reason": fr}]});
        assert_eq!(
            decode_response(OA, &body).unwrap().stop_reason,
            want,
            "{fr}"
        );
    }
    for (fr, want) in [
        ("STOP", StopReason::EndTurn),
        ("MAX_TOKENS", StopReason::MaxTokens),
        ("SAFETY", StopReason::ContentFilter),
    ] {
        let body =
            json!({"candidates": [{"content": {"parts": [{"text": "x"}]}, "finishReason": fr}]});
        assert_eq!(
            decode_response(GE, &body).unwrap().stop_reason,
            want,
            "{fr}"
        );
    }
    for (sr, want) in [
        ("end_turn", StopReason::EndTurn),
        ("max_tokens", StopReason::MaxTokens),
        ("stop_sequence", StopReason::StopSequence),
        ("tool_use", StopReason::ToolUse),
        ("refusal", StopReason::ContentFilter),
    ] {
        let body = json!({"id": "x", "model": "m", "content": [], "stop_reason": sr});
        assert_eq!(
            decode_response(AN, &body).unwrap().stop_reason,
            want,
            "{sr}"
        );
    }
}

#[test]
fn openai_tool_calls_with_stop_finish_reason() {
    // Some OpenAI-compatible servers (Ollama) say "stop" with tool calls.
    let body = json!({"id": "x", "model": "m", "choices": [{"message": {"content": null,
        "tool_calls": [{"id": "c", "type": "function", "function": {"name": "f", "arguments": "{}"}}]},
        "finish_reason": "stop"}]});
    assert_eq!(
        decode_response(OA, &body).unwrap().stop_reason,
        StopReason::ToolUse
    );
}

#[test]
fn upstream_error_bodies() {
    let body = json!({"error": {"message": "bad key", "type": "invalid_request_error"}});
    assert!(
        matches!(decode_response(OA, &body), Err(TranslateError::Invalid(m)) if m.contains("bad key"))
    );
    let body =
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}});
    assert!(decode_response(AN, &body).is_err());
    assert!(decode_response(OA, &json!({"id": "x", "choices": []})).is_err());
}

#[test]
fn error_bodies() {
    assert_eq!(
        encode_error(AN, 429, "slow down"),
        json!({"type": "error", "error": {"type": "rate_limit_error", "message": "slow down"}})
    );
    for (status, ty) in [
        (400, "invalid_request_error"),
        (401, "authentication_error"),
        (500, "api_error"),
        (502, "api_error"),
        (529, "overloaded_error"),
        (503, "overloaded_error"),
    ] {
        assert_eq!(
            encode_error(AN, status, "m")["error"]["type"],
            json!(ty),
            "{status}"
        );
    }
    let oa = encode_error(OA, 401, "no key");
    assert_eq!(oa["error"]["message"], json!("no key"));
    assert_eq!(oa["error"]["type"], json!("authentication_error"));
    assert_eq!(oa["error"]["code"], json!("invalid_api_key"));
    assert_eq!(encode_error(OA, 500, "x")["error"]["code"], json!("500"));
    assert_eq!(
        encode_error(GE, 429, "quota"),
        json!({"error": {"code": 429, "message": "quota", "status": "RESOURCE_EXHAUSTED"}})
    );
    assert_eq!(
        encode_error(GE, 400, "x")["error"]["status"],
        json!("INVALID_ARGUMENT")
    );
}
