mod common;

use common::{
    assert_json_golden, assert_sse_golden, decode_stream, encode_stream, events_json, fixture_path,
    parse_frames, Normalizer,
};
use hub_ir::{StopReason, StreamEvent, Usage, WireFormat};
use hub_translate::{SseEvent, SseParser, StreamDecoder, StreamEncoder};
use pretty_assertions::assert_eq;
use serde_json::{json, Value};

const OA: WireFormat = WireFormat::OpenaiChat;
const AN: WireFormat = WireFormat::AnthropicMessages;
const GE: WireFormat = WireFormat::Gemini;

const CHUNK_SIZES: &[usize] = &[1, 2, 3, 5, 7, 11, 64, 1 << 20];

fn normalized(events: &[StreamEvent]) -> Value {
    let mut v = events_json(events);
    Normalizer::default().normalize(&mut v);
    v
}

/// Decode a recorded stream at many chunkings (all must agree), compare with
/// the IR golden, then re-encode for every client format.
fn check_stream(upstream: WireFormat, file: &str, golden: &str) -> Vec<StreamEvent> {
    let bytes = std::fs::read(fixture_path(&format!("streams/{file}"))).unwrap();
    let reference = decode_stream(upstream, &bytes, usize::MAX);
    let reference_norm = normalized(&reference);
    for &n in CHUNK_SIZES {
        let ev = decode_stream(upstream, &bytes, n);
        assert_eq!(reference_norm, normalized(&ev), "{file}: chunk size {n}");
    }
    assert_json_golden(
        &format!("streams/{golden}.ir.golden.json"),
        &events_json(&reference),
    );
    for (fmt, suffix) in [(AN, "anthropic"), (OA, "openai"), (GE, "gemini")] {
        let sse = encode_stream(fmt, &reference);
        assert_sse_golden(&format!("streams/{golden}.to_{suffix}.golden.sse"), &sse);
    }
    reference
}

#[test]
fn openai_tool_stream() {
    let ev = check_stream(OA, "openai_tools.sse", "openai_tools");
    // Text block, then one block per tool call, contiguous indexes.
    let starts: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            StreamEvent::TextStart { index } => Some((*index, "text")),
            StreamEvent::ToolUseStart { index, .. } => Some((*index, "tool")),
            _ => None,
        })
        .collect();
    assert_eq!(starts, vec![(0, "text"), (1, "tool"), (2, "tool")]);
    // Usage precedes Stop.
    let n = ev.len();
    assert!(matches!(ev[n - 2], StreamEvent::Usage { .. }));
    assert_eq!(
        ev[n - 1],
        StreamEvent::Stop {
            stop_reason: StopReason::ToolUse
        }
    );
}

#[test]
fn anthropic_thinking_stream() {
    let ev = check_stream(AN, "anthropic_thinking.sse", "anthropic_thinking");
    assert!(ev.contains(&StreamEvent::ThinkingSignature {
        index: 0,
        signature: "EqQBCgIYAhIM1gbcDa".into()
    }));
    assert!(ev.contains(&StreamEvent::TextDelta {
        index: 1,
        text: "Xin chào 🌏! ".into()
    }));
}

#[test]
fn gemini_function_stream() {
    let ev = check_stream(GE, "gemini_function.sse", "gemini_function");
    let crlf = std::fs::read(fixture_path("streams/gemini_function_crlf.sse")).unwrap();
    for &n in CHUNK_SIZES {
        assert_eq!(
            normalized(&ev),
            normalized(&decode_stream(GE, &crlf, n)),
            "crlf chunk {n}"
        );
    }
    assert_eq!(
        ev.last(),
        Some(&StreamEvent::Stop {
            stop_reason: StopReason::ToolUse
        })
    );
    assert!(ev.contains(&StreamEvent::Usage {
        usage: Usage {
            input_tokens: 100,
            output_tokens: 55,
            cache_read_tokens: 20,
            cache_write_tokens: 0
        }
    }));
}

// ------------------------------------------------------------- SseParser

#[test]
fn sse_parser_basics() {
    let mut p = SseParser::new();
    let text = "event: a\ndata: line1\ndata: line2\n\n: comment\n\ndata:no-space\r\n\r\nid: 5\nretry: 10\ndata: x\r\rdata: {\"k\": \"é\"}\n\n";
    let got = p.push(text.as_bytes());
    assert_eq!(
        got,
        vec![
            SseEvent {
                event: Some("a".into()),
                data: "line1\nline2".into()
            },
            SseEvent {
                event: None,
                data: "no-space".into()
            },
            SseEvent {
                event: None,
                data: "x".into()
            },
            SseEvent {
                event: None,
                data: "{\"k\": \"é\"}".into()
            },
        ]
    );
    assert!(p.finish().is_empty());
}

#[test]
fn sse_parser_split_utf8_and_crlf() {
    let text = "data: chào 🌏\r\n\r\nevent: e\r\ndata: 2\r\n\r\n";
    let bytes = text.as_bytes();
    for split in 0..bytes.len() {
        let mut p = SseParser::new();
        let mut got = p.push(&bytes[..split]);
        got.extend(p.push(&bytes[split..]));
        got.extend(p.finish());
        assert_eq!(
            got,
            vec![
                SseEvent {
                    event: None,
                    data: "chào 🌏".into()
                },
                SseEvent {
                    event: Some("e".into()),
                    data: "2".into()
                },
            ],
            "split at {split}"
        );
    }
}

#[test]
fn sse_parser_finish_flushes_unterminated_event() {
    let mut p = SseParser::new();
    assert!(p.push(b"data: tail").is_empty());
    assert_eq!(
        p.finish(),
        vec![SseEvent {
            event: None,
            data: "tail".into()
        }]
    );
    // Trailing lone CR is held until finish.
    let mut p = SseParser::new();
    assert!(p.push(b"data: x\r").is_empty());
    assert_eq!(
        p.finish(),
        vec![SseEvent {
            event: None,
            data: "x".into()
        }]
    );
}

#[test]
fn sse_parser_ignores_events_without_data() {
    let mut p = SseParser::new();
    assert!(p.push(b"event: ping\n\n:hb\n\n").is_empty());
}

// --------------------------------------------------------- decoder edges

fn feed_all(fmt: WireFormat, datas: &[&str]) -> Vec<StreamEvent> {
    let mut d = StreamDecoder::new(fmt);
    let mut out = Vec::new();
    for s in datas {
        out.extend(
            d.feed(&SseEvent {
                event: None,
                data: s.to_string(),
            })
            .unwrap(),
        );
    }
    out.extend(d.finish());
    out
}

#[test]
fn openai_stream_without_usage_stops_at_done() {
    let ev = feed_all(
        OA,
        &[
            r#"{"id":"c","model":"m","choices":[{"index":0,"delta":{"role":"assistant","content":"hi"},"finish_reason":null}]}"#,
            r#"{"id":"c","model":"m","choices":[{"index":0,"delta":{},"finish_reason":"length"}]}"#,
            "[DONE]",
        ],
    );
    assert_eq!(
        ev,
        vec![
            StreamEvent::Start {
                id: "c".into(),
                model: "m".into()
            },
            StreamEvent::TextStart { index: 0 },
            StreamEvent::TextDelta {
                index: 0,
                text: "hi".into()
            },
            StreamEvent::BlockStop { index: 0 },
            StreamEvent::Stop {
                stop_reason: StopReason::MaxTokens
            },
        ]
    );
}

#[test]
fn openai_stream_usage_in_finish_chunk_and_reasoning() {
    let ev = feed_all(
        OA,
        &[
            r#"{"id":"c","model":"m","choices":[{"index":0,"delta":{"reasoning_content":"hmm"}}]}"#,
            r#"{"id":"c","model":"m","choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}"#,
        ],
    );
    assert_eq!(
        ev,
        vec![
            StreamEvent::Start {
                id: "c".into(),
                model: "m".into()
            },
            StreamEvent::ThinkingStart { index: 0 },
            StreamEvent::ThinkingDelta {
                index: 0,
                text: "hmm".into()
            },
            StreamEvent::BlockStop { index: 0 },
            StreamEvent::TextStart { index: 1 },
            StreamEvent::TextDelta {
                index: 1,
                text: "ok".into()
            },
            StreamEvent::BlockStop { index: 1 },
            StreamEvent::Usage {
                usage: Usage {
                    input_tokens: 5,
                    output_tokens: 2,
                    ..Default::default()
                }
            },
            StreamEvent::Stop {
                stop_reason: StopReason::EndTurn
            },
        ]
    );
}

#[test]
fn truncated_stream_gets_block_stop_and_stop() {
    let ev = feed_all(
        OA,
        &[
            r#"{"id":"c","model":"m","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"t","function":{"name":"f","arguments":"{"}}]}}]}"#,
        ],
    );
    assert_eq!(
        &ev[ev.len() - 2..],
        &[
            StreamEvent::BlockStop { index: 0 },
            StreamEvent::Stop {
                stop_reason: StopReason::ToolUse
            },
        ]
    );
    // Empty upstream stream: nothing synthesized.
    assert!(feed_all(OA, &[]).is_empty());
}

#[test]
fn stream_error_events() {
    let ev = feed_all(
        OA,
        &[r#"{"error":{"message":"boom","type":"server_error"}}"#],
    );
    assert_eq!(
        ev,
        vec![StreamEvent::Error {
            message: "boom".into(),
            kind: Some("server_error".into()),
        }]
    );
    let ev = feed_all(
        AN,
        &[r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#],
    );
    assert_eq!(
        ev,
        vec![StreamEvent::Error {
            message: "Overloaded".into(),
            kind: Some("overloaded_error".into()),
        }]
    );
    let mut d = StreamDecoder::new(AN);
    assert!(d
        .feed(&SseEvent {
            event: None,
            data: "{not json".into()
        })
        .is_err());
}

#[test]
fn anthropic_redacted_thinking_kept_and_unknown_blocks_skipped() {
    let ev = feed_all(
        AN,
        &[
            r#"{"type":"message_start","message":{"id":"m1","model":"c","usage":{"input_tokens":3,"output_tokens":1}}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"redacted_thinking","data":"x"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"mystery_block","foo":1}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"mystery_delta","foo":2}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"a"}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}"#,
            r#"{"type":"message_stop"}"#,
        ],
    );
    assert_eq!(
        ev,
        vec![
            StreamEvent::Start {
                id: "m1".into(),
                model: "c".into()
            },
            StreamEvent::Usage {
                usage: Usage {
                    input_tokens: 3,
                    output_tokens: 1,
                    ..Default::default()
                }
            },
            StreamEvent::RedactedThinking {
                index: 0,
                data: "x".into()
            },
            StreamEvent::BlockStop { index: 0 },
            StreamEvent::TextStart { index: 1 },
            StreamEvent::TextDelta {
                index: 1,
                text: "a".into()
            },
            StreamEvent::BlockStop { index: 1 },
            StreamEvent::Usage {
                usage: Usage {
                    output_tokens: 4,
                    ..Default::default()
                }
            },
            StreamEvent::Stop {
                stop_reason: StopReason::EndTurn
            },
        ]
    );

    // Anthropic clients get the block back verbatim; others never see it.
    let an = encode_stream(AN, &ev);
    let frames = parse_frames(&an);
    let start = frames
        .iter()
        .find(|(e, _)| e.as_deref() == Some("content_block_start"))
        .unwrap();
    assert_eq!(
        start.1["content_block"],
        json!({"type": "redacted_thinking", "data": "x"})
    );
    assert_eq!(start.1["index"], json!(0));
    assert!(frames
        .iter()
        .any(|(e, d)| e.as_deref() == Some("content_block_stop") && d["index"] == json!(0)));
    for fmt in [OA, GE] {
        let out = encode_stream(fmt, &ev);
        assert!(!out.contains("redacted"), "{fmt:?}: {out}");
        assert!(out.contains("\"a\""), "{fmt:?}: text survives");
    }
}

#[test]
fn gemini_blocked_prompt() {
    let ev = feed_all(
        GE,
        &[r#"{"promptFeedback":{"blockReason":"SAFETY"},"usageMetadata":{"promptTokenCount":7}}"#],
    );
    assert_eq!(
        ev.last(),
        Some(&StreamEvent::Stop {
            stop_reason: StopReason::ContentFilter
        })
    );
}

// --------------------------------------------------------- encoder edges

fn enc(fmt: WireFormat, events: &[StreamEvent]) -> Vec<(Option<String>, Value)> {
    parse_frames(&encode_stream(fmt, events))
}

#[test]
fn anthropic_encoder_buffers_usage() {
    let frames = enc(
        AN,
        &[
            StreamEvent::Start {
                id: "chatcmpl-1".into(),
                model: "gpt".into(),
            },
            StreamEvent::TextStart { index: 0 },
            StreamEvent::TextDelta {
                index: 0,
                text: "hey".into(),
            },
            StreamEvent::BlockStop { index: 0 },
            StreamEvent::Usage {
                usage: Usage {
                    input_tokens: 10,
                    output_tokens: 3,
                    cache_read_tokens: 4,
                    cache_write_tokens: 0,
                },
            },
            StreamEvent::Stop {
                stop_reason: StopReason::EndTurn,
            },
        ],
    );
    let names: Vec<_> = frames.iter().map(|(e, _)| e.clone().unwrap()).collect();
    assert_eq!(
        names,
        [
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop"
        ]
    );
    assert_eq!(frames[4].1["usage"]["output_tokens"], json!(3));
    assert_eq!(frames[4].1["usage"]["input_tokens"], json!(10));
    assert_eq!(frames[4].1["usage"]["cache_read_input_tokens"], json!(4));
    assert_eq!(frames[4].1["delta"]["stop_reason"], json!("end_turn"));
    assert_eq!(frames[0].1["message"]["id"], json!("chatcmpl-1"));
}

#[test]
fn anthropic_encoder_message_start_includes_early_usage() {
    let frames = enc(
        AN,
        &[
            StreamEvent::Start {
                id: "m".into(),
                model: "c".into(),
            },
            StreamEvent::Usage {
                usage: Usage {
                    input_tokens: 99,
                    ..Default::default()
                },
            },
            StreamEvent::TextDelta {
                index: 0,
                text: "x".into(),
            },
        ],
    );
    assert_eq!(frames[0].1["message"]["usage"]["input_tokens"], json!(99));
    // TextDelta without TextStart opens the block; finish closes everything.
    let names: Vec<_> = frames.iter().map(|(e, _)| e.clone().unwrap()).collect();
    assert_eq!(
        names,
        [
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop"
        ]
    );
}

#[test]
fn anthropic_encoder_error_mid_stream() {
    let frames = enc(
        AN,
        &[
            StreamEvent::Start {
                id: "m".into(),
                model: "c".into(),
            },
            StreamEvent::TextDelta {
                index: 0,
                text: "x".into(),
            },
            StreamEvent::error("upstream died"),
            StreamEvent::Stop {
                stop_reason: StopReason::EndTurn,
            },
        ],
    );
    let last = frames.last().unwrap();
    assert_eq!(last.0.as_deref(), Some("error"));
    assert_eq!(
        last.1,
        json!({"type": "error", "error": {"type": "api_error", "message": "upstream died"}})
    );
}

#[test]
fn openai_encoder_frames() {
    let text = encode_stream(
        OA,
        &[
            StreamEvent::Start {
                id: "msg_1".into(),
                model: "claude".into(),
            },
            StreamEvent::TextStart { index: 0 },
            StreamEvent::TextDelta {
                index: 0,
                text: "a".into(),
            },
            StreamEvent::BlockStop { index: 0 },
            StreamEvent::ToolUseStart {
                index: 1,
                id: "toolu_1".into(),
                name: "f".into(),
            },
            StreamEvent::ToolInputDelta {
                index: 1,
                partial_json: "{\"x\":".into(),
            },
            StreamEvent::ToolInputDelta {
                index: 1,
                partial_json: "1}".into(),
            },
            StreamEvent::BlockStop { index: 1 },
            StreamEvent::Stop {
                stop_reason: StopReason::ToolUse,
            },
        ],
    );
    assert!(text.ends_with("data: [DONE]\n\n"));
    assert_eq!(text.matches("[DONE]").count(), 1);
    let frames = parse_frames(&text);
    let ids: std::collections::HashSet<_> = frames[..frames.len() - 1]
        .iter()
        .map(|(_, d)| (d["id"].clone(), d["created"].clone(), d["model"].clone()))
        .collect();
    assert_eq!(ids.len(), 1, "consistent id/created/model");
    assert_eq!(
        frames[0].1["choices"][0]["delta"]["role"],
        json!("assistant")
    );
    assert_eq!(
        frames[2].1["choices"][0]["delta"]["tool_calls"][0],
        json!({"index": 0, "id": "toolu_1", "type": "function", "function": {"name": "f", "arguments": ""}})
    );
    let fin = &frames[frames.len() - 2].1;
    assert_eq!(fin["choices"][0]["finish_reason"], json!("tool_calls"));
    // No usage known → no usage chunk.
    assert!(frames.iter().all(|(_, d)| d.get("usage").is_none()));
}

#[test]
fn openai_encoder_without_stop_still_terminates() {
    let text = encode_stream(
        OA,
        &[
            StreamEvent::Start {
                id: "x".into(),
                model: "m".into(),
            },
            StreamEvent::TextDelta {
                index: 0,
                text: "partial".into(),
            },
            StreamEvent::Usage {
                usage: Usage {
                    input_tokens: 1,
                    output_tokens: 1,
                    ..Default::default()
                },
            },
        ],
    );
    let frames = parse_frames(&text);
    let n = frames.len();
    assert_eq!(
        frames[n - 3].1["choices"][0]["finish_reason"],
        json!("stop")
    );
    assert_eq!(frames[n - 2].1["choices"], json!([]));
    assert_eq!(frames[n - 2].1["usage"]["total_tokens"], json!(2));
    assert_eq!(frames[n - 1].1, json!("[DONE]"));
}

#[test]
fn encoder_ignores_events_after_stop() {
    let mut e = StreamEncoder::new(AN);
    e.encode(&StreamEvent::Start {
        id: "m".into(),
        model: "c".into(),
    });
    assert!(!e
        .encode(&StreamEvent::Stop {
            stop_reason: StopReason::EndTurn
        })
        .is_empty());
    assert!(e
        .encode(&StreamEvent::TextDelta {
            index: 0,
            text: "late".into()
        })
        .is_empty());
    assert!(e.finish().is_empty());
}

/// Usage events folded into one total (they are cumulative, merged by max).
fn fold_usage(events: &[StreamEvent]) -> (Vec<StreamEvent>, Usage) {
    let mut total = Usage::default();
    let mut rest = Vec::new();
    for e in events {
        match e {
            StreamEvent::Usage { usage } => total.merge_max(usage),
            other => rest.push(other.clone()),
        }
    }
    (rest, total)
}

#[test]
fn anthropic_passthrough_preserves_semantics() {
    // Anthropic upstream → Anthropic client: decoding the re-encoded stream
    // yields the same IR events.
    let bytes = std::fs::read(fixture_path("streams/anthropic_thinking.sse")).unwrap();
    let ir = decode_stream(AN, &bytes, 17);
    let again = encode_stream(AN, &ir);
    let ir2 = decode_stream(AN, again.as_bytes(), 5);
    assert_eq!(fold_usage(&ir), fold_usage(&ir2));
    // Same for OpenAI → OpenAI.
    let bytes = std::fs::read(fixture_path("streams/openai_tools.sse")).unwrap();
    let ir = decode_stream(OA, &bytes, 13);
    let again = encode_stream(OA, &ir);
    assert_eq!(
        fold_usage(&ir),
        fold_usage(&decode_stream(OA, again.as_bytes(), 3))
    );
}
