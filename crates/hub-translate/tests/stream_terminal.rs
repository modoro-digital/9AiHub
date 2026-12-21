//! Terminal-event tracking and error-type preservation in the stream codecs.

use hub_ir::{StreamEvent, WireFormat};
use hub_translate::{SseEvent, StreamDecoder, StreamEncoder};
use serde_json::{json, Value};

fn decoder(fmt: WireFormat, events: &[(&str, &str)]) -> (StreamDecoder, Vec<StreamEvent>) {
    let mut d = StreamDecoder::new(fmt);
    let mut out = Vec::new();
    for (event, data) in events {
        let ev = SseEvent {
            event: (!event.is_empty()).then(|| event.to_string()),
            data: data.to_string(),
        };
        out.extend(d.feed(&ev).expect("feed"));
    }
    (d, out)
}

#[test]
fn openai_terminal_needs_finish_reason_or_done() {
    let chunk = r#"{"id":"c","model":"m","choices":[{"index":0,"delta":{"content":"part"},"finish_reason":null}]}"#;
    let (d, _) = decoder(WireFormat::OpenaiChat, &[("", chunk)]);
    assert!(!d.saw_terminal(), "content only: truncated");

    let fin = r#"{"id":"c","model":"m","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#;
    let (d, _) = decoder(WireFormat::OpenaiChat, &[("", chunk), ("", fin)]);
    assert!(d.saw_terminal());

    let (d, _) = decoder(WireFormat::OpenaiChat, &[("", chunk), ("", "[DONE]")]);
    assert!(d.saw_terminal());
}

#[test]
fn anthropic_terminal_needs_stop() {
    let start = r#"{"type":"message_start","message":{"id":"m","model":"c","usage":{"input_tokens":1,"output_tokens":1}}}"#;
    let block =
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#;
    let delta =
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}}"#;
    let (d, _) = decoder(
        WireFormat::AnthropicMessages,
        &[("message_start", start), ("", block), ("", delta)],
    );
    assert!(!d.saw_terminal());
    let (d, _) = decoder(
        WireFormat::AnthropicMessages,
        &[
            ("", start),
            ("", block),
            ("", delta),
            ("", r#"{"type":"message_stop"}"#),
        ],
    );
    assert!(d.saw_terminal());
}

#[test]
fn gemini_terminal_needs_finish_reason() {
    let part = r#"{"candidates":[{"content":{"parts":[{"text":"a"}]}}]}"#;
    let (d, _) = decoder(WireFormat::Gemini, &[("", part)]);
    assert!(!d.saw_terminal());
    let fin = r#"{"candidates":[{"content":{"parts":[{"text":"b"}]},"finishReason":"STOP"}]}"#;
    let (d, _) = decoder(WireFormat::Gemini, &[("", part), ("", fin)]);
    assert!(d.saw_terminal());
}

#[test]
fn error_kinds_are_decoded() {
    let (_, ev) = decoder(
        WireFormat::AnthropicMessages,
        &[(
            "error",
            r#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#,
        )],
    );
    assert_eq!(
        ev,
        vec![StreamEvent::Error {
            message: "slow down".into(),
            kind: Some("rate_limit_error".into())
        }]
    );
    let (_, ev) = decoder(
        WireFormat::Gemini,
        &[(
            "",
            r#"{"error":{"code":503,"message":"busy","status":"UNAVAILABLE"}}"#,
        )],
    );
    assert_eq!(
        ev,
        vec![StreamEvent::Error {
            message: "busy".into(),
            kind: Some("overloaded_error".into())
        }]
    );
}

fn encode(fmt: WireFormat, ev: StreamEvent) -> Value {
    let mut e = StreamEncoder::new(fmt);
    let frames = e.encode(&ev);
    let frame = frames.last().expect("frame");
    let data = frame
        .lines()
        .find_map(|l| l.strip_prefix("data:"))
        .expect("data line");
    serde_json::from_str(data.trim()).expect("json")
}

#[test]
fn error_kinds_are_encoded_per_client_format() {
    let overloaded = StreamEvent::Error {
        message: "Overloaded".into(),
        kind: Some("overloaded_error".into()),
    };
    assert_eq!(
        encode(WireFormat::AnthropicMessages, overloaded.clone()),
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})
    );
    let v = encode(WireFormat::OpenaiChat, overloaded.clone());
    assert_eq!(v["error"]["type"], "overloaded_error");
    assert_eq!(v["error"]["code"], "overloaded");
    let v = encode(WireFormat::Gemini, overloaded);
    assert_eq!(v["error"]["status"], "UNAVAILABLE");

    // OpenAI-style rate limit type → Anthropic rate_limit_error.
    let rl = StreamEvent::Error {
        message: "x".into(),
        kind: Some("rate_limit_exceeded".into()),
    };
    assert_eq!(
        encode(WireFormat::AnthropicMessages, rl)["error"]["type"],
        "rate_limit_error"
    );
    // Unknown → api_error.
    assert_eq!(
        encode(WireFormat::AnthropicMessages, StreamEvent::error("x"))["error"]["type"],
        "api_error"
    );
}
