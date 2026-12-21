//! OpenAI Responses API (`/v1/responses`) client format: request decoding,
//! response and stream encoding (ADR-006). Set `BLESS=1` to rewrite goldens.

mod common;

use std::collections::HashMap;

use common::{
    assert_json_golden, assert_sse_golden, decode_stream, encode_stream, fixture_path, load_json,
    parse_frames,
};
use hub_ir::{
    ChatResponse, ContentPart, Role, StopReason, StreamEvent, ToolChoice, Usage, WireFormat,
};
use hub_translate::{
    decode_request, decode_response, encode_error, encode_request, encode_response,
    encode_responses_response, ResponsesContext, StreamEncoder, TranslateError,
};
use pretty_assertions::assert_eq;
use serde_json::{json, Value};

const RS: WireFormat = WireFormat::OpenaiResponses;
const OA: WireFormat = WireFormat::OpenaiChat;
const AN: WireFormat = WireFormat::AnthropicMessages;
const GE: WireFormat = WireFormat::Gemini;

fn frames(text: &str) -> Vec<(String, Value)> {
    parse_frames(text)
        .into_iter()
        .map(|(e, d)| (e.expect("Responses frames carry `event:`"), d))
        .collect()
}

/// Structural checks every Responses stream must pass (see the streaming
/// events reference): event name == data.type, sequence numbers 0..n,
/// created → in_progress first, exactly one terminal event last, and every
/// output item added is done with the same id at the same output index.
fn check_sequence(text: &str) -> Vec<(String, Value)> {
    let fr = frames(text);
    assert!(fr.len() >= 3, "{text}");
    for (i, (ev, d)) in fr.iter().enumerate() {
        assert_eq!(d["type"].as_str(), Some(ev.as_str()));
        assert_eq!(d["sequence_number"], json!(i), "sequence at {i}");
    }
    assert_eq!(fr[0].0, "response.created");
    assert_eq!(fr[0].1["response"]["status"], "in_progress");
    assert_eq!(fr[1].0, "response.in_progress");
    let terminal = [
        "response.completed",
        "response.incomplete",
        "response.failed",
    ];
    let last = &fr.last().unwrap().0;
    assert!(terminal.contains(&last.as_str()), "last event {last}");
    assert_eq!(
        fr.iter()
            .filter(|(e, _)| terminal.contains(&e.as_str()))
            .count(),
        1
    );
    let resp_id = fr[0].1["response"]["id"].as_str().unwrap().to_string();
    assert!(resp_id.starts_with("resp_"));
    assert_eq!(fr.last().unwrap().1["response"]["id"], resp_id.as_str());
    let mut added: HashMap<u64, String> = HashMap::new();
    let mut done: HashMap<u64, Value> = HashMap::new();
    for (e, d) in &fr {
        match e.as_str() {
            "response.output_item.added" => {
                let oi = d["output_index"].as_u64().unwrap();
                assert_eq!(oi as usize, added.len(), "output indexes are contiguous");
                added.insert(oi, d["item"]["id"].as_str().unwrap().to_string());
            }
            "response.output_item.done" => {
                let oi = d["output_index"].as_u64().unwrap();
                assert_eq!(
                    added.get(&oi).map(String::as_str),
                    d["item"]["id"].as_str(),
                    "done matches added"
                );
                assert!(done.insert(oi, d["item"].clone()).is_none());
            }
            ev if ev.contains(".delta")
                || ev.ends_with(".done") && ev != "response.output_item.done" =>
            {
                let oi = d["output_index"].as_u64().unwrap();
                assert_eq!(
                    added.get(&oi).map(String::as_str),
                    d["item_id"].as_str(),
                    "{ev} refers to an open item"
                );
                assert!(!done.contains_key(&oi), "{ev} after output_item.done");
            }
            _ => {}
        }
    }
    if last != "response.failed" {
        assert_eq!(added.len(), done.len(), "every item is closed");
        let output = fr.last().unwrap().1["response"]["output"].clone();
        let mut items: Vec<(u64, Value)> = done.into_iter().collect();
        items.sort_by_key(|(k, _)| *k);
        let items: Vec<Value> = items.into_iter().map(|(_, v)| v).collect();
        assert_eq!(output, Value::Array(items), "final output == done items");
    }
    fr
}

// ---------------------------------------------------------------- request

#[test]
fn golden_codex_request() {
    let body = load_json("requests/responses_codex.json");
    let ir = decode_request(RS, &body).unwrap();
    assert_json_golden(
        "requests/responses_codex.ir.golden.json",
        &serde_json::to_value(&ir).unwrap(),
    );
    for (fmt, suffix, model) in [
        (OA, "openai", "gpt-4o"),
        (AN, "anthropic", "claude-sonnet-4-5"),
        (GE, "gemini", "gemini-2.5-pro"),
    ] {
        let out = encode_request(fmt, &ir, model).unwrap();
        assert_json_golden(
            &format!("requests/responses_codex.to_{suffix}.golden.json"),
            &out,
        );
    }

    // Semantics behind the golden.
    assert_eq!(ir.source_format, Some(RS));
    assert!(ir.stream);
    assert_eq!(ir.thinking.as_ref().map(|t| t.budget_tokens), Some(8192));
    assert_eq!(ir.tool_choice, Some(ToolChoice::Auto));
    // instructions + the leading developer message form the system prompt.
    assert_eq!(ir.system.len(), 2);
    let names: Vec<&str> = ir.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["shell", "apply_patch", "mcp__docs__search"]);
    let patch = &ir.tools[1].input_schema;
    assert_eq!(patch["required"], json!(["input"]));
    assert!(patch["properties"]["input"]["description"]
        .as_str()
        .unwrap()
        .contains("lark grammar"));
    // Tool calls and outputs pair up by call_id (Squeeze relies on this).
    let uses: Vec<(String, String)> = ir
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|p| match p {
            ContentPart::ToolUse { id, name, .. } => Some((id.clone(), name.clone())),
            _ => None,
        })
        .collect();
    let results: Vec<String> = ir
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|p| match p {
            ContentPart::ToolResult { tool_use_id, .. } => Some(tool_use_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        uses,
        vec![
            ("call_shell_1".into(), "shell".into()),
            ("call_patch_1".into(), "apply_patch".into()),
            ("call_mcp_1".into(), "mcp__docs__search".into()),
        ]
    );
    assert_eq!(results, vec!["call_shell_1", "call_patch_1", "call_mcp_1"]);
    // Our reasoning blob comes back as signed thinking; OpenAI's encrypted
    // reasoning is dropped.
    let thinking: Vec<&ContentPart> = ir
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .filter(|p| matches!(p, ContentPart::Thinking { .. }))
        .collect();
    assert_eq!(
        thinking,
        vec![&ContentPart::Thinking {
            text: "The user wants the tests run.".into(),
            signature: Some("EqQBCkYIBxgCKkBsig".into()),
        }]
    );
    // Roles alternate (assistant turns merged, tool outputs merged).
    let roles: Vec<Role> = ir.messages.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        vec![
            Role::User,
            Role::User,
            Role::Assistant,
            Role::User,
            Role::Assistant,
            Role::User,
            Role::Assistant,
            Role::User
        ]
    );
    // The hosted web_search tool is reported, not sent.
    let ctx = ResponsesContext::from_request(&body);
    assert_eq!(ctx.dropped_tools, vec!["web_search".to_string()]);
}

#[test]
fn string_input_and_options() {
    let ir = decode_request(
        RS,
        &json!({"model": "m", "input": "hi", "instructions": "be brief",
                "max_output_tokens": 300, "temperature": 0.2, "top_p": 0.9,
                "tool_choice": {"type": "function", "name": "f"},
                "tools": [{"type": "function", "name": "f", "parameters": {"type": "object"}}],
                "reasoning": {"effort": "high"}}),
    )
    .unwrap();
    assert_eq!(ir.messages.len(), 1);
    assert_eq!(ir.messages[0].content, vec![ContentPart::text("hi")]);
    assert_eq!(ir.system, vec![ContentPart::text("be brief")]);
    assert_eq!(ir.max_tokens, Some(300));
    assert_eq!(ir.temperature, Some(0.2));
    assert_eq!(ir.top_p, Some(0.9));
    assert_eq!(ir.tool_choice, Some(ToolChoice::Tool { name: "f".into() }));
    assert_eq!(ir.thinking.unwrap().budget_tokens, 24576);
    assert!(!ir.stream);

    // Easy input messages without `type`, `required` tool choice.
    let ir = decode_request(
        RS,
        &json!({"model": "m", "tool_choice": "required",
                "input": [{"role": "user", "content": "a"}, {"role": "assistant", "content": "b"}]}),
    )
    .unwrap();
    assert_eq!(ir.messages.len(), 2);
    assert_eq!(ir.tool_choice, Some(ToolChoice::Any));

    // Forcing a hosted (dropped) tool degrades to auto.
    let ir = decode_request(
        RS,
        &json!({"model": "m", "input": "x", "tools": [{"type": "web_search"}],
                "tool_choice": {"type": "function", "name": "web_search"}}),
    )
    .unwrap();
    assert!(ir.tools.is_empty());
    assert_eq!(ir.tool_choice, Some(ToolChoice::Auto));
}

#[test]
fn stateful_features_are_rejected() {
    let bad = [
        json!({"model": "m", "input": "x", "previous_response_id": "resp_123"}),
        json!({"model": "m", "input": "x", "conversation": "conv_1"}),
        json!({"model": "m", "input": "x", "background": true}),
        json!({"model": "m", "input": [{"type": "item_reference", "id": "msg_1"}]}),
        json!({"model": "m"}),
        json!({"model": "m", "input": 5}),
    ];
    for b in bad {
        let e = decode_request(RS, &b).unwrap_err();
        assert!(matches!(e, TranslateError::Invalid(_)), "{b}: {e}");
    }
    let e = decode_request(
        RS,
        &json!({"model": "m", "input": "x", "previous_response_id": "resp_1"}),
    )
    .unwrap_err();
    assert!(e.to_string().contains("previous_response_id"), "{e}");
    // `null` / empty values are fine (Codex sends store=false, no previous id).
    decode_request(
        RS,
        &json!({"model": "m", "input": "x", "previous_response_id": null, "store": false}),
    )
    .unwrap();
}

#[test]
fn responses_is_not_an_upstream_format() {
    let ir = decode_request(RS, &json!({"model": "m", "input": "x"})).unwrap();
    assert!(matches!(
        encode_request(RS, &ir, "m"),
        Err(TranslateError::Unsupported(_))
    ));
    assert!(matches!(
        decode_response(RS, &json!({"id": "x"})),
        Err(TranslateError::Unsupported(_))
    ));
}

#[test]
fn errors_use_openai_shape() {
    for (status, ty) in [
        (400, "invalid_request_error"),
        (401, "authentication_error"),
        (429, "rate_limit_error"),
        (503, "overloaded_error"),
        (500, "api_error"),
    ] {
        let e = encode_error(RS, status, "boom");
        assert_eq!(e, encode_error(OA, status, "boom"));
        assert_eq!(e["error"]["type"], ty);
        assert_eq!(e["error"]["message"], "boom");
    }
}

// --------------------------------------------------------------- response

#[test]
fn golden_responses_from_upstream_responses() {
    for (upstream, name) in [
        (OA, "openai_tools"),
        (AN, "anthropic_thinking"),
        (GE, "gemini_function"),
    ] {
        let body = load_json(&format!("responses/{name}.json"));
        let ir = decode_response(upstream, &body).unwrap();
        let out = encode_response(RS, &ir);
        assert_json_golden(&format!("responses/{name}.to_responses.golden.json"), &out);
        assert_eq!(out["object"], "response");
        assert!(out["id"].as_str().unwrap().starts_with("resp_"));
    }
}

fn ctx_with_custom_tool() -> ResponsesContext {
    ResponsesContext::from_request(&json!({
        "tools": [
            {"type": "custom", "name": "apply_patch", "format": {"type": "text"}},
            {"type": "namespace", "name": "mcp__docs__", "tools": [
                {"type": "function", "name": "search", "parameters": {"type": "object"}}]}
        ]
    }))
}

#[test]
fn response_restores_custom_and_namespaced_tools() {
    let resp = ChatResponse {
        id: "msg_1".into(),
        model: "claude-x".into(),
        content: vec![
            ContentPart::text("Patching."),
            ContentPart::tool_use(
                "toolu_1",
                "apply_patch",
                json!({"input": "*** Begin Patch\n*** End Patch\n"}),
            ),
            ContentPart::tool_use("toolu_2", "mcp__docs__search", json!({"q": "x"})),
            ContentPart::tool_use("toolu_3", "shell", json!({"command": ["ls"]})),
        ],
        stop_reason: StopReason::ToolUse,
        usage: Usage {
            input_tokens: 10,
            output_tokens: 5,
            cache_read_tokens: 90,
            cache_write_tokens: 3,
        },
    };
    let out = encode_responses_response(&resp, &ctx_with_custom_tool());
    let items = out["output"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert_eq!(items[0]["type"], "message");
    assert_eq!(items[0]["content"][0]["type"], "output_text");
    assert_eq!(items[0]["content"][0]["text"], "Patching.");
    assert_eq!(items[1]["type"], "custom_tool_call");
    assert_eq!(items[1]["call_id"], "toolu_1");
    assert_eq!(items[1]["name"], "apply_patch");
    assert_eq!(items[1]["input"], "*** Begin Patch\n*** End Patch\n");
    assert_eq!(items[2]["type"], "function_call");
    assert_eq!(items[2]["name"], "search");
    assert_eq!(items[2]["namespace"], "mcp__docs__");
    assert_eq!(items[2]["arguments"], r#"{"q":"x"}"#);
    assert_eq!(items[3]["name"], "shell");
    assert!(items[3].get("namespace").is_none());
    assert_eq!(out["status"], "completed");
    assert_eq!(
        out["usage"],
        json!({"input_tokens": 103,
               "input_tokens_details": {"cached_tokens": 90, "cache_write_tokens": 3},
               "output_tokens": 5, "output_tokens_details": {"reasoning_tokens": 0},
               "total_tokens": 108})
    );

    let truncated = ChatResponse {
        stop_reason: StopReason::MaxTokens,
        ..resp
    };
    let out = encode_responses_response(&truncated, &ResponsesContext::default());
    assert_eq!(out["status"], "incomplete");
    assert_eq!(out["incomplete_details"]["reason"], "max_output_tokens");
}

/// Codex's next request sends our output items back verbatim: they must decode
/// to the same IR tool calls and thinking (signature intact).
#[test]
fn tool_call_round_trip() {
    let ctx = ctx_with_custom_tool();
    let resp = ChatResponse {
        id: "msg_1".into(),
        model: "claude-x".into(),
        content: vec![
            ContentPart::Thinking {
                text: "Need a patch.".into(),
                signature: Some("sig-abc".into()),
            },
            ContentPart::RedactedThinking {
                data: "opaque".into(),
            },
            ContentPart::tool_use("toolu_1", "apply_patch", json!({"input": "PATCH"})),
            ContentPart::tool_use("toolu_2", "mcp__docs__search", json!({"q": "x"})),
        ],
        stop_reason: StopReason::ToolUse,
        usage: Usage::default(),
    };
    let out = encode_responses_response(&resp, &ctx);
    let mut input = vec![json!({"role": "user", "content": "fix it"})];
    input.extend(out["output"].as_array().unwrap().iter().cloned());
    input.push(json!({"type": "custom_tool_call_output", "call_id": "toolu_1", "output": "Done!"}));
    input.push(json!({"type": "function_call_output", "call_id": "toolu_2", "output": "3 hits"}));
    let next = json!({
        "model": "m", "input": input,
        "tools": [
            {"type": "custom", "name": "apply_patch", "format": {"type": "text"}},
            {"type": "namespace", "name": "mcp__docs__", "tools": [
                {"type": "function", "name": "search", "parameters": {"type": "object"}}]}
        ]
    });
    let ir = decode_request(RS, &next).unwrap();
    assert_eq!(ir.messages.len(), 3);
    assert_eq!(ir.messages[1].role, Role::Assistant);
    assert_eq!(ir.messages[1].content, resp.content);
    assert_eq!(
        ir.messages[2].content,
        vec![
            ContentPart::tool_result("toolu_1", vec![ContentPart::text("Done!")], false),
            ContentPart::tool_result("toolu_2", vec![ContentPart::text("3 hits")], false),
        ]
    );
    // And Anthropic gets the signed thinking back.
    let an = encode_request(AN, &ir, "claude-x").unwrap();
    assert_eq!(an["messages"][1]["content"][0]["type"], "thinking");
    assert_eq!(an["messages"][1]["content"][0]["signature"], "sig-abc");
    assert_eq!(an["messages"][1]["content"][1]["type"], "redacted_thinking");
}

// ----------------------------------------------------------------- stream

fn check_stream_golden(upstream: WireFormat, file: &str, golden: &str) -> Vec<(String, Value)> {
    let bytes = std::fs::read(fixture_path(&format!("streams/{file}"))).unwrap();
    let ir = decode_stream(upstream, &bytes, usize::MAX);
    let sse = encode_stream(RS, &ir);
    assert_sse_golden(&format!("streams/{golden}.to_responses.golden.sse"), &sse);
    check_sequence(&sse)
}

#[test]
fn golden_streams() {
    let fr = check_stream_golden(OA, "openai_tools.sse", "openai_tools");
    let items: Vec<&str> = fr
        .iter()
        .filter(|(e, _)| e == "response.output_item.done")
        .map(|(_, d)| d["item"]["type"].as_str().unwrap())
        .collect();
    assert_eq!(items, vec!["message", "function_call", "function_call"]);
    assert_eq!(fr.last().unwrap().0, "response.completed");

    let fr = check_stream_golden(AN, "anthropic_thinking.sse", "anthropic_thinking");
    assert!(fr.iter().any(|(e, _)| e == "response.reasoning_text.delta"));
    let reasoning = fr
        .iter()
        .find(|(e, d)| e == "response.output_item.done" && d["item"]["type"] == "reasoning")
        .unwrap();
    assert!(reasoning.1["item"]["encrypted_content"]
        .as_str()
        .unwrap()
        .starts_with("9aihub-r1:"));

    check_stream_golden(GE, "gemini_function.sse", "gemini_function");
}

fn encode_with(ctx: ResponsesContext, events: &[StreamEvent]) -> String {
    let mut enc = StreamEncoder::new(RS).with_responses_context(ctx);
    let mut s = String::new();
    for ev in events {
        s.extend(enc.encode(ev));
    }
    s.extend(enc.finish());
    s
}

#[test]
fn stream_custom_tool_and_reasoning_round_trip() {
    let events = vec![
        StreamEvent::Start {
            id: "msg_up".into(),
            model: "claude-x".into(),
        },
        StreamEvent::ThinkingStart { index: 0 },
        StreamEvent::ThinkingDelta {
            index: 0,
            text: "Think".into(),
        },
        StreamEvent::ThinkingSignature {
            index: 0,
            signature: "sig".into(),
        },
        StreamEvent::BlockStop { index: 0 },
        StreamEvent::ToolUseStart {
            index: 1,
            id: "toolu_1".into(),
            name: "apply_patch".into(),
        },
        StreamEvent::ToolInputDelta {
            index: 1,
            partial_json: "{\"input\": \"*** Begin".into(),
        },
        StreamEvent::ToolInputDelta {
            index: 1,
            partial_json: " Patch\"}".into(),
        },
        StreamEvent::BlockStop { index: 1 },
        StreamEvent::ToolUseStart {
            index: 2,
            id: "toolu_2".into(),
            name: "mcp__docs__search".into(),
        },
        StreamEvent::ToolInputDelta {
            index: 2,
            partial_json: "{\"q\":\"x\"}".into(),
        },
        StreamEvent::Usage {
            usage: Usage {
                input_tokens: 7,
                output_tokens: 9,
                ..Usage::default()
            },
        },
        // No BlockStop for index 2: Stop closes it.
        StreamEvent::Stop {
            stop_reason: StopReason::ToolUse,
        },
    ];
    let sse = encode_with(ctx_with_custom_tool(), &events);
    let fr = check_sequence(&sse);
    let names: Vec<&str> = fr.iter().map(|(e, _)| e.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "response.created",
            "response.in_progress",
            "response.output_item.added",
            "response.content_part.added",
            "response.reasoning_text.delta",
            "response.reasoning_text.done",
            "response.content_part.done",
            "response.output_item.done",
            "response.output_item.added",
            "response.custom_tool_call_input.delta",
            "response.custom_tool_call_input.done",
            "response.output_item.done",
            "response.output_item.added",
            "response.function_call_arguments.delta",
            "response.function_call_arguments.done",
            "response.output_item.done",
            "response.completed",
        ]
    );
    let done = &fr.last().unwrap().1["response"];
    assert_eq!(done["usage"]["input_tokens"], 7);
    assert_eq!(done["usage"]["output_tokens"], 9);
    let out = done["output"].as_array().unwrap();
    assert_eq!(out[1]["type"], "custom_tool_call");
    assert_eq!(out[1]["input"], "*** Begin Patch");
    assert_eq!(out[2]["namespace"], "mcp__docs__");
    assert_eq!(out[2]["name"], "search");
    assert_eq!(out[2]["arguments"], "{\"q\":\"x\"}");
    // No `[DONE]` trailer in the Responses API.
    assert!(!sse.contains("[DONE]"));

    // The streamed items feed the next request and decode back to the IR.
    let mut input = vec![json!({"role": "user", "content": "go"})];
    input.extend(out.iter().cloned());
    let ir = decode_request(
        RS,
        &json!({"model": "m", "input": input, "tools": [
            {"type": "custom", "name": "apply_patch"},
            {"type": "namespace", "name": "mcp__docs__", "tools": [{"type": "function", "name": "search"}]}]}),
    )
    .unwrap();
    assert_eq!(
        ir.messages[1].content,
        vec![
            ContentPart::Thinking {
                text: "Think".into(),
                signature: Some("sig".into())
            },
            ContentPart::tool_use(
                "toolu_1",
                "apply_patch",
                json!({"input": "*** Begin Patch"})
            ),
            ContentPart::tool_use("toolu_2", "mcp__docs__search", json!({"q": "x"})),
        ]
    );
}

#[test]
fn stream_terminal_variants() {
    let text = |stop: Option<StopReason>, err: Option<&str>| {
        let mut evs = vec![
            StreamEvent::Start {
                id: "x".into(),
                model: "m".into(),
            },
            StreamEvent::TextDelta {
                index: 0,
                text: "Hi".into(),
            },
        ];
        if let Some(s) = stop {
            evs.push(StreamEvent::Stop { stop_reason: s });
        }
        if let Some(e) = err {
            evs.push(StreamEvent::Error {
                message: e.into(),
                kind: Some("rate_limit_error".into()),
            });
        }
        encode_with(ResponsesContext::default(), &evs)
    };
    // Max tokens → response.incomplete with the reason.
    let fr = check_sequence(&text(Some(StopReason::MaxTokens), None));
    let last = &fr.last().unwrap();
    assert_eq!(last.0, "response.incomplete");
    assert_eq!(
        last.1["response"]["incomplete_details"]["reason"],
        "max_output_tokens"
    );
    // Upstream error mid-stream → response.failed with an OpenAI error code.
    let fr = check_sequence(&text(None, Some("slow down")));
    let last = &fr.last().unwrap();
    assert_eq!(last.0, "response.failed");
    assert_eq!(last.1["response"]["status"], "failed");
    assert_eq!(
        last.1["response"]["error"],
        json!({"code": "rate_limit_exceeded", "message": "slow down"})
    );
    // Stream without Stop: finish() completes it.
    let fr = check_sequence(&text(None, None));
    assert_eq!(fr.last().unwrap().0, "response.completed");
    let msg = &fr.last().unwrap().1["response"]["output"][0];
    assert_eq!(msg["content"][0]["text"], "Hi");
}
