//! Google Gemini generateContent ⇄ IR (provider side only).

use std::collections::HashMap;

use hub_ir::{
    ChatRequest, ChatResponse, ContentPart, ImageSource, Role, StopReason, ToolChoice, Usage,
    WireFormat,
};
use serde_json::{json, Map, Value};

use crate::util::{
    ensure_object, get_str, get_u64, guess_mime, join_text, merge_extra, short_id, tool_call_id,
};
use crate::Result;

/// JSON-schema keys Gemini's OpenAPI-subset schema rejects.
const STRIPPED_SCHEMA_KEYS: &[&str] = &["$schema", "additionalProperties", "$id", "$comment"];

/// Dummy thought signature accepted by Gemini 3 for function calls that did
/// not originate from Gemini (documented by Google for history transfer).
const DUMMY_THOUGHT_SIGNATURE: &str = "skip_thought_signature_validator";

/// Recursively remove schema keys Gemini rejects. Property *names* inside
/// `properties` are preserved even if they collide with stripped keys.
pub fn clean_schema(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, val) in m {
                if STRIPPED_SCHEMA_KEYS.contains(&k.as_str()) {
                    continue;
                }
                let cleaned = if k == "properties" {
                    match val {
                        Value::Object(props) => Value::Object(
                            props
                                .iter()
                                .map(|(pk, pv)| (pk.clone(), clean_schema(pv)))
                                .collect(),
                        ),
                        other => clean_schema(other),
                    }
                } else {
                    clean_schema(val)
                };
                out.insert(k.clone(), cleaned);
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(clean_schema).collect()),
        other => other.clone(),
    }
}

/// Gemini rejects OBJECT schemas with empty `properties`.
fn is_empty_object_schema(v: &Value) -> bool {
    let props_empty = match v.get("properties") {
        None => true,
        Some(Value::Object(p)) => p.is_empty(),
        Some(_) => false,
    };
    props_empty && v.get("anyOf").is_none() && v.get("oneOf").is_none()
}

fn encode_image(source: &ImageSource) -> Value {
    match source {
        ImageSource::Base64 { media_type, data } => {
            json!({"inlineData": {"mimeType": media_type, "data": data}})
        }
        ImageSource::Url { url } => {
            json!({"fileData": {"mimeType": guess_mime(url), "fileUri": url}})
        }
    }
}

pub(crate) fn encode_request(req: &ChatRequest, upstream_model: &str) -> Result<Value> {
    let mut body = Map::new();
    let dummy_signatures = upstream_model.contains("gemini-3");

    // Gemini functionResponse needs the function NAME; resolve by tool id.
    let names: HashMap<&str, &str> = req
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .filter_map(|p| match p {
            ContentPart::ToolUse { id, name, .. } => Some((id.as_str(), name.as_str())),
            _ => None,
        })
        .collect();

    let mut contents: Vec<(Role, Vec<Value>)> = Vec::new();
    for m in &req.messages {
        let mut parts: Vec<Value> = Vec::new();
        let mut first_call = true;
        for p in &m.content {
            match p {
                ContentPart::Text { text, .. } if !text.is_empty() => {
                    parts.push(json!({"text": text}));
                }
                ContentPart::Image { source, .. } => parts.push(encode_image(source)),
                ContentPart::ToolUse { name, input, .. } => {
                    let mut part = Map::new();
                    part.insert(
                        "functionCall".into(),
                        json!({"name": name, "args": ensure_object(input)}),
                    );
                    if dummy_signatures && first_call {
                        part.insert("thoughtSignature".into(), json!(DUMMY_THOUGHT_SIGNATURE));
                    }
                    first_call = false;
                    parts.push(Value::Object(part));
                }
                ContentPart::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                    ..
                } => {
                    let name = names
                        .get(tool_use_id.as_str())
                        .copied()
                        .unwrap_or(tool_use_id.as_str());
                    let text = join_text(content, "\n");
                    let response = if *is_error {
                        json!({"error": text})
                    } else {
                        json!({"content": text})
                    };
                    parts.push(json!({"functionResponse": {"name": name, "response": response}}));
                    for c in content {
                        if let ContentPart::Image { source, .. } = c {
                            parts.push(encode_image(source));
                        }
                    }
                }
                // Thinking from other providers cannot be replayed to Gemini.
                _ => {}
            }
        }
        if parts.is_empty() {
            continue;
        }
        match contents.last_mut() {
            Some((role, existing)) if *role == m.role => existing.extend(parts),
            _ => contents.push((m.role, parts)),
        }
    }
    let contents: Vec<Value> = contents
        .into_iter()
        .map(|(role, parts)| {
            let role = match role {
                Role::User => "user",
                Role::Assistant => "model",
            };
            json!({"role": role, "parts": parts})
        })
        .collect();
    body.insert("contents".into(), Value::Array(contents));

    if !req.system.is_empty() {
        let text = join_text(&req.system, "\n\n");
        if !text.is_empty() {
            body.insert(
                "systemInstruction".into(),
                json!({"parts": [{"text": text}]}),
            );
        }
    }

    if !req.tools.is_empty() {
        let decls: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                let mut d = Map::new();
                d.insert("name".into(), json!(t.name));
                if let Some(desc) = &t.description {
                    d.insert("description".into(), json!(desc));
                }
                let schema = clean_schema(&t.input_schema);
                if !is_empty_object_schema(&schema) {
                    d.insert("parameters".into(), schema);
                }
                Value::Object(d)
            })
            .collect();
        body.insert("tools".into(), json!([{"functionDeclarations": decls}]));
        if let Some(tc) = &req.tool_choice {
            let cfg = match tc {
                ToolChoice::Auto => json!({"mode": "AUTO"}),
                ToolChoice::Any => json!({"mode": "ANY"}),
                ToolChoice::None => json!({"mode": "NONE"}),
                ToolChoice::Tool { name } => {
                    json!({"mode": "ANY", "allowedFunctionNames": [name]})
                }
            };
            body.insert("toolConfig".into(), json!({"functionCallingConfig": cfg}));
        }
    }

    let mut gen = Map::new();
    if let Some(mt) = req.max_tokens {
        gen.insert("maxOutputTokens".into(), json!(mt));
    }
    if let Some(t) = req.temperature {
        gen.insert("temperature".into(), crate::util::f32_json(t));
    }
    if let Some(p) = req.top_p {
        gen.insert("topP".into(), crate::util::f32_json(p));
    }
    if !req.stop.is_empty() {
        gen.insert("stopSequences".into(), json!(req.stop));
    }
    if let Some(th) = &req.thinking {
        gen.insert(
            "thinkingConfig".into(),
            json!({"thinkingBudget": th.budget_tokens, "includeThoughts": true}),
        );
    }
    if !gen.is_empty() {
        body.insert("generationConfig".into(), Value::Object(gen));
    }
    merge_extra(&mut body, req, WireFormat::Gemini);
    Ok(Value::Object(body))
}

// --------------------------------------------------------------- response

pub(crate) fn map_finish_reason(s: &str) -> StopReason {
    match s {
        "MAX_TOKENS" => StopReason::MaxTokens,
        "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" | "IMAGE_SAFETY" => {
            StopReason::ContentFilter
        }
        "MALFORMED_FUNCTION_CALL" | "UNEXPECTED_TOOL_CALL" => StopReason::Error,
        _ => StopReason::EndTurn,
    }
}

pub(crate) fn finish_reason_str(r: StopReason) -> &'static str {
    match r {
        StopReason::EndTurn | StopReason::StopSequence | StopReason::ToolUse => "STOP",
        StopReason::MaxTokens => "MAX_TOKENS",
        StopReason::ContentFilter => "SAFETY",
        StopReason::Error => "OTHER",
    }
}

pub(crate) fn decode_usage(u: &Value) -> Usage {
    let prompt = get_u64(u.get("promptTokenCount"));
    let cached = get_u64(u.get("cachedContentTokenCount"));
    Usage {
        input_tokens: prompt.saturating_sub(cached),
        output_tokens: get_u64(u.get("candidatesTokenCount"))
            + get_u64(u.get("thoughtsTokenCount")),
        cache_read_tokens: cached,
        cache_write_tokens: 0,
    }
}

pub(crate) fn encode_usage(u: &Usage) -> Value {
    let prompt = u.input_tokens + u.cache_read_tokens + u.cache_write_tokens;
    let mut m = Map::new();
    m.insert("promptTokenCount".into(), json!(prompt));
    m.insert("candidatesTokenCount".into(), json!(u.output_tokens));
    m.insert("totalTokenCount".into(), json!(prompt + u.output_tokens));
    if u.cache_read_tokens > 0 {
        m.insert("cachedContentTokenCount".into(), json!(u.cache_read_tokens));
    }
    Value::Object(m)
}

/// Decode the parts of one candidate.
pub(crate) fn decode_parts(parts: &[Value]) -> Vec<ContentPart> {
    let mut out = Vec::new();
    for p in parts {
        if let Some(fc) = p.get("functionCall") {
            out.push(ContentPart::ToolUse {
                id: get_str(fc.get("id"))
                    .map(str::to_string)
                    .unwrap_or_else(tool_call_id),
                name: get_str(fc.get("name")).unwrap_or_default().to_string(),
                input: fc.get("args").cloned().unwrap_or_else(|| json!({})),
                cache_control: None,
            });
        } else if let Some(text) = get_str(p.get("text")) {
            if p.get("thought").and_then(Value::as_bool) == Some(true) {
                out.push(ContentPart::Thinking {
                    text: text.to_string(),
                    signature: None,
                });
            } else {
                out.push(ContentPart::text(text));
            }
        } else if let Some(d) = p.get("inlineData") {
            if let (Some(mt), Some(data)) = (get_str(d.get("mimeType")), get_str(d.get("data"))) {
                out.push(ContentPart::image(ImageSource::Base64 {
                    media_type: mt.to_string(),
                    data: data.to_string(),
                }));
            }
        }
    }
    out
}

pub(crate) fn decode_response(body: &Value) -> Result<ChatResponse> {
    let cand = body.pointer("/candidates/0");
    let parts = cand
        .and_then(|c| c.pointer("/content/parts"))
        .and_then(Value::as_array)
        .map(|a| decode_parts(a))
        .unwrap_or_default();
    let mut stop_reason = match cand.and_then(|c| get_str(c.get("finishReason"))) {
        Some(r) => map_finish_reason(r),
        None if body.pointer("/promptFeedback/blockReason").is_some() => StopReason::ContentFilter,
        None => StopReason::EndTurn,
    };
    if stop_reason == StopReason::EndTurn
        && parts
            .iter()
            .any(|p| matches!(p, ContentPart::ToolUse { .. }))
    {
        stop_reason = StopReason::ToolUse;
    }
    Ok(ChatResponse {
        id: get_str(body.get("responseId"))
            .map(str::to_string)
            .unwrap_or_else(|| format!("gen-{}", short_id())),
        model: get_str(body.get("modelVersion"))
            .unwrap_or_default()
            .to_string(),
        content: parts,
        stop_reason,
        usage: body
            .get("usageMetadata")
            .map(decode_usage)
            .unwrap_or_default(),
    })
}

pub(crate) fn encode_part(p: &ContentPart) -> Option<Value> {
    match p {
        ContentPart::Text { text, .. } => Some(json!({"text": text})),
        ContentPart::Thinking { text, .. } => Some(json!({"text": text, "thought": true})),
        ContentPart::Image { source, .. } => Some(encode_image(source)),
        ContentPart::ToolUse { name, input, .. } => {
            Some(json!({"functionCall": {"name": name, "args": ensure_object(input)}}))
        }
        ContentPart::ToolResult { .. } | ContentPart::RedactedThinking { .. } => None,
    }
}

pub(crate) fn encode_response(resp: &ChatResponse) -> Value {
    let parts: Vec<Value> = resp.content.iter().filter_map(encode_part).collect();
    json!({
        "candidates": [{
            "content": {"role": "model", "parts": parts},
            "finishReason": finish_reason_str(resp.stop_reason),
            "index": 0,
        }],
        "usageMetadata": encode_usage(&resp.usage),
        "modelVersion": resp.model,
        "responseId": resp.id,
    })
}
