mod common;

use common::{assert_json_golden, load_json};
use hub_ir::{ContentPart, ImageSource, Role, ToolChoice, WireFormat};
use hub_translate::{decode_request, encode_request, TranslateError};
use pretty_assertions::assert_eq;
use serde_json::json;

const OA: WireFormat = WireFormat::OpenaiChat;
const AN: WireFormat = WireFormat::AnthropicMessages;
const GE: WireFormat = WireFormat::Gemini;

/// Decode a client fixture and check IR + all three upstream encodings.
fn check_all(client: WireFormat, name: &str) {
    let body = load_json(&format!("requests/{name}.json"));
    let ir = decode_request(client, &body).unwrap();
    assert_json_golden(
        &format!("requests/{name}.ir.golden.json"),
        &serde_json::to_value(&ir).unwrap(),
    );
    for (fmt, suffix, model) in [
        (OA, "openai", "gpt-4o"),
        (AN, "anthropic", "claude-sonnet-4-5"),
        (GE, "gemini", "gemini-2.5-pro"),
    ] {
        let out = encode_request(fmt, &ir, model).unwrap();
        assert_json_golden(&format!("requests/{name}.to_{suffix}.golden.json"), &out);
    }
}

#[test]
fn golden_openai_basic() {
    check_all(OA, "openai_basic");
}

#[test]
fn golden_openai_tools() {
    check_all(OA, "openai_tools");
}

#[test]
fn golden_openai_images() {
    check_all(OA, "openai_images");
}

#[test]
fn golden_anthropic_thinking() {
    check_all(AN, "anthropic_thinking");
}

#[test]
fn golden_anthropic_claude_code_cache() {
    check_all(AN, "anthropic_claude_code_cache");
}

/// Collect every `cache_control` value in a JSON tree with its JSON pointer.
fn cache_controls(v: &serde_json::Value, path: String, out: &mut Vec<(String, serde_json::Value)>) {
    match v {
        serde_json::Value::Object(o) => {
            for (k, child) in o {
                if k == "cache_control" {
                    out.push((path.clone(), child.clone()));
                } else {
                    cache_controls(child, format!("{path}/{k}"), out);
                }
            }
        }
        serde_json::Value::Array(a) => {
            for (i, child) in a.iter().enumerate() {
                cache_controls(child, format!("{path}/{i}"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn anthropic_to_anthropic_preserves_cache_breakpoints() {
    let body = load_json("requests/anthropic_claude_code_cache.json");
    let ir = decode_request(AN, &body).unwrap();
    assert_eq!(ir.source_format, Some(AN));
    let out = encode_request(AN, &ir, "claude-sonnet-4-5").unwrap();
    // System, tools and messages come back as identical JSON values,
    // breakpoints (including the `ttl` option) and redacted_thinking included.
    assert_eq!(out["system"], body["system"]);
    assert_eq!(out["tools"], body["tools"]);
    assert_eq!(out["messages"], body["messages"]);
    let (mut want, mut got) = (Vec::new(), Vec::new());
    cache_controls(&body, String::new(), &mut want);
    cache_controls(&out, String::new(), &mut got);
    assert_eq!(want.len(), 4, "fixture uses Anthropic's maximum of 4");
    want.sort_by(|a, b| a.0.cmp(&b.0));
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(want, got);
}

#[test]
fn cache_control_dropped_for_openai_and_gemini() {
    let body = load_json("requests/anthropic_claude_code_cache.json");
    let ir = decode_request(AN, &body).unwrap();
    for (fmt, model) in [
        (OA, "gpt-4o"),
        (OA, "anthropic/claude-sonnet-4.5"),
        (GE, "gemini-2.5-pro"),
    ] {
        let out = encode_request(fmt, &ir, model).unwrap();
        let mut found = Vec::new();
        cache_controls(&out, String::new(), &mut found);
        assert!(found.is_empty(), "{fmt:?}/{model}: {found:?}");
        let text = out.to_string();
        assert!(
            !text.contains("redacted"),
            "{fmt:?}: redacted_thinking dropped"
        );
        assert!(!text.contains("EmwKAhgB"), "{fmt:?}: no opaque data leaks");
    }
}

#[test]
fn redacted_thinking_round_trip() {
    let body = json!({"model": "claude", "max_tokens": 100, "messages": [
        {"role": "user", "content": [{"type": "text", "text": "hi"}]},
        {"role": "assistant", "content": [
            {"type": "redacted_thinking", "data": "opaque=="},
            {"type": "text", "text": "hello"}]},
        {"role": "user", "content": [{"type": "text", "text": "more"}]}
    ]});
    let ir = decode_request(AN, &body).unwrap();
    assert_eq!(
        ir.messages[1].content[0],
        ContentPart::RedactedThinking {
            data: "opaque==".into()
        }
    );
    // IR JSON round trip.
    let ir_json = serde_json::to_value(&ir).unwrap();
    assert_eq!(
        serde_json::from_value::<hub_ir::ChatRequest>(ir_json).unwrap(),
        ir
    );
    let out = encode_request(AN, &ir, "claude").unwrap();
    assert_eq!(out["messages"], body["messages"]);
    let oa = encode_request(OA, &ir, "gpt-4o").unwrap();
    assert_eq!(
        oa["messages"][1],
        json!({"role": "assistant", "content": "hello"})
    );
}

#[test]
fn ir_v1_json_still_parses() {
    // IR serialized before v2: no cache_control, no source_format, marker in extra.
    let old = json!({
        "model": "m",
        "system": [{"type": "text", "text": "s"}],
        "messages": [{"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t", "content": [{"type": "text", "text": "ok"}]}
        ]}],
        "tools": [{"name": "f", "input_schema": {"type": "object"}}],
        "stream": false
    });
    let ir: hub_ir::ChatRequest = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(ir.source_format, None);
    assert_eq!(ir.tools[0].cache_control, None);
    assert_eq!(ir.messages[0].content[0].cache_control(), None);
    // And serializes without the new optional fields.
    let mut back = serde_json::to_value(&ir).unwrap();
    back["messages"][0]["content"][0]
        .as_object_mut()
        .unwrap()
        .remove("is_error");
    assert_eq!(back, old);
}

#[test]
fn openai_decode_details() {
    let ir = decode_request(OA, &load_json("requests/openai_tools.json")).unwrap();
    // Consecutive tool messages (and the user text after them) merge into
    // one user message.
    assert_eq!(ir.messages[2].role, Role::User);
    assert_eq!(ir.messages[2].content.len(), 3);
    assert_eq!(ir.messages.len(), 5);
    // Invalid JSON arguments are preserved under _raw.
    match &ir.messages[1].content[1] {
        ContentPart::ToolUse { input, .. } => {
            assert_eq!(input, &json!({"_raw": "{\"path\": \"src\", oops"}))
        }
        other => panic!("unexpected {other:?}"),
    }
    // Empty arguments → {}.
    match &ir.messages[3].content[1] {
        ContentPart::ToolUse { input, .. } => assert_eq!(input, &json!({})),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(ir.tool_choice, Some(ToolChoice::Any));
    assert_eq!(ir.max_tokens, Some(4096));
    assert_eq!(ir.thinking.as_ref().unwrap().budget_tokens, 8192);
    assert_eq!(ir.stop, vec!["END".to_string(), "STOP".to_string()]);
    assert_eq!(ir.extra.get("parallel_tool_calls"), Some(&json!(true)));
    assert_eq!(ir.source_format, Some(OA));
    assert!(ir.extra.get("_hub_source_format").is_none());
    // Tool without parameters gets an empty object schema.
    assert_eq!(
        ir.tools[2].input_schema,
        json!({"type": "object", "properties": {}})
    );
}

#[test]
fn reasoning_effort_mapping() {
    for (effort, budget) in [("low", 2048), ("medium", 8192), ("high", 24576)] {
        let body = json!({"model": "m", "messages": [], "reasoning_effort": effort});
        let ir = decode_request(OA, &body).unwrap();
        assert_eq!(ir.thinking.unwrap().budget_tokens, budget);
    }
}

#[test]
fn openai_images_decode() {
    let ir = decode_request(OA, &load_json("requests/openai_images.json")).unwrap();
    let c = &ir.messages[0].content;
    assert!(
        matches!(&c[1], ContentPart::Image { source: ImageSource::Base64 { media_type, .. }, .. } if media_type == "image/png")
    );
    assert!(
        matches!(&c[2], ContentPart::Image { source: ImageSource::Url { url }, .. } if url.starts_with("https://"))
    );
    assert!(ir.has_images());
}

#[test]
fn extra_passthrough_only_same_format() {
    let ir = decode_request(OA, &load_json("requests/openai_basic.json")).unwrap();
    let to_oa = encode_request(OA, &ir, "gpt-4o").unwrap();
    assert_eq!(to_oa["seed"], json!(42));
    assert_eq!(to_oa["user"], json!("user-123"));
    assert!(to_oa.get("_hub_source_format").is_none());
    assert!(to_oa.get("source_format").is_none());
    // Our stream_options wins over the client's.
    assert_eq!(to_oa["stream_options"], json!({"include_usage": true}));
    let to_an = encode_request(AN, &ir, "claude").unwrap();
    assert!(to_an.get("seed").is_none());
    assert!(to_an.get("_hub_source_format").is_none());
}

#[test]
fn anthropic_requires_max_tokens() {
    let ir = decode_request(
        OA,
        &json!({"model": "m", "messages": [{"role": "user", "content": "hi"}]}),
    )
    .unwrap();
    let out = encode_request(AN, &ir, "claude").unwrap();
    assert_eq!(out["max_tokens"], json!(8192));
    assert!(ir.extra.is_empty());
    assert_eq!(ir.source_format, Some(OA));
}

#[test]
fn anthropic_thinking_budget_fits_max_tokens() {
    let body = json!({"model": "m", "max_tokens": 4000, "reasoning_effort": "high",
        "messages": [{"role": "user", "content": "hi"}], "temperature": 0.2,
        "tool_choice": "required", "tools": [{"type": "function", "function": {"name": "t"}}]});
    let ir = decode_request(OA, &body).unwrap();
    let out = encode_request(AN, &ir, "claude").unwrap();
    assert_eq!(out["max_tokens"], json!(4000));
    assert_eq!(out["thinking"]["budget_tokens"], json!(3744));
    assert!(out.get("temperature").is_none());
    assert_eq!(out["tool_choice"], json!({"type": "auto"}));

    // No max_tokens: raised above the budget.
    let body = json!({"model": "m", "reasoning_effort": "high", "messages": [{"role": "user", "content": "hi"}]});
    let out = encode_request(AN, &decode_request(OA, &body).unwrap(), "claude").unwrap();
    assert_eq!(out["max_tokens"], json!(24576 + 8192));
}

#[test]
fn anthropic_merges_and_reorders() {
    let body = json!({"model": "m", "max_tokens": 10, "messages": [
        {"role": "user", "content": "a"},
        {"role": "user", "content": [{"type": "text", "text": "b"},
            {"type": "tool_result", "tool_use_id": "call.1:x", "content": "r"}]},
        {"role": "assistant", "content": [{"type": "thinking", "thinking": "unsigned"}]},
        {"role": "assistant", "content": ""},
        {"role": "user", "content": "c"}
    ]});
    let ir = decode_request(AN, &body).unwrap();
    let out = encode_request(AN, &ir, "claude").unwrap();
    assert_eq!(
        out["messages"],
        json!([{"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "call_1_x", "content": [{"type": "text", "text": "r"}]},
            {"type": "text", "text": "a"},
            {"type": "text", "text": "b"},
            {"type": "text", "text": "c"}
        ]}])
    );
}

#[test]
fn openai_tool_results_precede_user_text() {
    let body = json!({"model": "m", "max_tokens": 10, "messages": [
        {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "f", "input": {"a": 1}}]},
        {"role": "user", "content": [
            {"type": "text", "text": "and also"},
            {"type": "tool_result", "tool_use_id": "t1", "content": "done", "is_error": true}
        ]}
    ]});
    let ir = decode_request(AN, &body).unwrap();
    let out = encode_request(OA, &ir, "gpt-4o").unwrap();
    assert_eq!(
        out["messages"],
        json!([
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": "t1", "type": "function", "function": {"name": "f", "arguments": "{\"a\":1}"}}]},
            {"role": "tool", "tool_call_id": "t1", "content": "Error: done"},
            {"role": "user", "content": "and also"}
        ])
    );
}

#[test]
fn openai_reasoning_models_use_max_completion_tokens() {
    let body = json!({"model": "m", "max_tokens": 100, "temperature": 0.3,
        "messages": [{"role": "user", "content": "x"}]});
    let ir = decode_request(OA, &body).unwrap();
    let out = encode_request(OA, &ir, "o3-mini").unwrap();
    assert_eq!(out["max_completion_tokens"], json!(100));
    assert!(out.get("max_tokens").is_none());
    assert!(out.get("temperature").is_none());
    let out = encode_request(OA, &ir, "openai/o3-mini").unwrap();
    assert_eq!(out["max_tokens"], json!(100));
}

#[test]
fn round_trip_openai_anthropic_openai() {
    for name in ["openai_basic", "openai_tools", "openai_images"] {
        let body = load_json(&format!("requests/{name}.json"));
        let mut ir = decode_request(OA, &body).unwrap();
        let an = encode_request(AN, &ir, &ir.model.clone()).unwrap();
        let mut back = decode_request(AN, &an).unwrap();
        // Fields that legitimately differ after a hop through Anthropic.
        ir.extra.clear();
        back.extra.clear();
        back.source_format = ir.source_format;
        if ir.max_tokens.is_none() {
            ir.max_tokens = back.max_tokens;
        }
        if ir.thinking.is_some() {
            // Thinking disables sampling params in the Anthropic encoding.
            back.temperature = ir.temperature;
            back.top_p = ir.top_p;
            back.tool_choice = ir.tool_choice.clone();
            back.thinking = ir.thinking.clone();
        }
        // System parts are merged/split differently but text must survive.
        assert_eq!(ir.system, back.system, "{name}: system");
        assert_eq!(ir, back, "{name}: IR round trip");
        // And back to OpenAI: messages identical to direct OpenAI encoding.
        let direct = encode_request(OA, &ir, "gpt-4o").unwrap();
        let via = encode_request(OA, &back, "gpt-4o").unwrap();
        assert_eq!(
            direct["messages"], via["messages"],
            "{name}: openai messages"
        );
        assert_eq!(direct["tools"], via["tools"], "{name}: openai tools");
    }
}

#[test]
fn round_trip_anthropic_openai_anthropic() {
    let body = json!({"model": "claude", "max_tokens": 500, "system": "sys",
        "messages": [
            {"role": "user", "content": "hi"},
            {"role": "assistant", "content": [
                {"type": "text", "text": "calling"},
                {"type": "tool_use", "id": "toolu_1", "name": "f", "input": {"q": [1, 2]}}]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": [{"type": "text", "text": "ok"}]},
                {"type": "text", "text": "next"}]}
        ],
        "tools": [{"name": "f", "input_schema": {"type": "object", "properties": {"q": {"type": "array"}}}}],
        "tool_choice": {"type": "tool", "name": "f"}});
    let mut ir = decode_request(AN, &body).unwrap();
    let oa = encode_request(OA, &ir, "claude").unwrap();
    let mut back = decode_request(OA, &oa).unwrap();
    // Only the source format differs.
    ir.extra.clear();
    back.extra.clear();
    back.source_format = ir.source_format;
    assert_eq!(ir, back);
    let again = encode_request(AN, &back, "claude").unwrap();
    assert_eq!(
        again["messages"],
        encode_request(AN, &ir, "claude").unwrap()["messages"]
    );
}

#[test]
fn gemini_function_response_resolves_name() {
    let ir = decode_request(OA, &load_json("requests/openai_tools.json")).unwrap();
    let out = encode_request(GE, &ir, "gemini-2.5-flash").unwrap();
    let contents = out["contents"].as_array().unwrap();
    let fr: Vec<_> = contents
        .iter()
        .flat_map(|c| c["parts"].as_array().unwrap())
        .filter_map(|p| p.get("functionResponse"))
        .collect();
    assert_eq!(fr.len(), 3);
    assert_eq!(fr[0]["name"], json!("read_file"));
    assert_eq!(fr[0]["response"], json!({"content": "fn main() {}"}));
    assert_eq!(fr[1]["name"], json!("list_dir"));
    // Roles alternate user/model after merging.
    let roles: Vec<_> = contents
        .iter()
        .map(|c| c["role"].as_str().unwrap())
        .collect();
    for w in roles.windows(2) {
        assert_ne!(w[0], w[1]);
    }
    // No thought signatures for Gemini 2.x.
    assert!(!out.to_string().contains("thoughtSignature"));
    let g3 = encode_request(GE, &ir, "gemini-3-pro-preview").unwrap();
    assert!(g3.to_string().contains("skip_thought_signature_validator"));
}

#[test]
fn gemini_schema_cleaning() {
    let schema = json!({
        "$schema": "x", "type": "object", "additionalProperties": false,
        "properties": {
            "additionalProperties": {"type": "string", "$schema": "y"},
            "nested": {"type": "array", "items": {"type": "object", "additionalProperties": true,
                "properties": {"a": {"type": "string"}}}}
        }
    });
    assert_eq!(
        hub_translate::clean_gemini_schema(&schema),
        json!({"type": "object", "properties": {
            "additionalProperties": {"type": "string"},
            "nested": {"type": "array", "items": {"type": "object", "properties": {"a": {"type": "string"}}}}
        }})
    );
}

#[test]
fn gemini_decode_request_unsupported() {
    let err = decode_request(GE, &json!({"contents": []})).unwrap_err();
    assert!(matches!(err, TranslateError::Unsupported(_)));
}

#[test]
fn invalid_requests() {
    assert!(matches!(
        decode_request(OA, &json!([])),
        Err(TranslateError::Invalid(_))
    ));
    assert!(matches!(
        decode_request(OA, &json!({"model": "m"})),
        Err(TranslateError::Invalid(_))
    ));
    assert!(matches!(
        decode_request(
            OA,
            &json!({"model": "m", "messages": [{"role": "wizard", "content": "x"}]})
        ),
        Err(TranslateError::Invalid(_))
    ));
    assert!(matches!(
        decode_request(
            AN,
            &json!({"model": "m", "messages": [{"role": "system", "content": "x"}]})
        ),
        Err(TranslateError::Invalid(_))
    ));
}
