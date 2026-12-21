//! OpenAI Chat Completions ⇄ IR.

use hub_ir::{
    ChatRequest, ChatResponse, ContentPart, Message, Role, StopReason, ThinkingConfig, Tool,
    ToolChoice, Usage,
};
use serde_json::{json, Map, Value};

use crate::util::{
    budget_to_effort, effort_to_budget, get_f32, get_str, get_u32, get_u64, image_from_url,
    image_to_url, join_text, merge_extra, now_unix, parse_args, stop_list, tool_call_id,
};
use crate::{Result, TranslateError};
use hub_ir::WireFormat;

const KNOWN_FIELDS: &[&str] = &[
    "model",
    "messages",
    "tools",
    "tool_choice",
    "max_tokens",
    "max_completion_tokens",
    "temperature",
    "top_p",
    "stop",
    "stream",
    "stream_options",
    "reasoning_effort",
];

// ---------------------------------------------------------------- request

pub(crate) fn decode_request(body: &Value) -> Result<ChatRequest> {
    let obj = body
        .as_object()
        .ok_or_else(|| TranslateError::Invalid("request body must be a JSON object".into()))?;
    let mut req = ChatRequest {
        model: get_str(obj.get("model")).unwrap_or_default().to_string(),
        ..Default::default()
    };

    let msgs = obj
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| TranslateError::Invalid("`messages` must be an array".into()))?;
    decode_messages(msgs, &mut req)?;

    if let Some(tools) = obj.get("tools").and_then(Value::as_array) {
        for t in tools {
            let Some(f) = t.get("function") else { continue };
            let name = get_str(f.get("name"))
                .ok_or_else(|| TranslateError::Invalid("tool function without name".into()))?;
            req.tools.push(Tool {
                name: name.to_string(),
                description: get_str(f.get("description")).map(str::to_string),
                input_schema: f
                    .get("parameters")
                    .filter(|p| !p.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                cache_control: None,
            });
        }
    }
    req.tool_choice = match obj.get("tool_choice") {
        Some(Value::String(s)) => match s.as_str() {
            "none" => Some(ToolChoice::None),
            "required" => Some(ToolChoice::Any),
            "auto" => Some(ToolChoice::Auto),
            _ => None,
        },
        Some(v @ Value::Object(_)) => match get_str(v.pointer("/function/name")) {
            Some(name) => Some(ToolChoice::Tool {
                name: name.to_string(),
            }),
            None => Some(ToolChoice::Auto),
        },
        _ => None,
    };

    req.max_tokens = get_u32(obj.get("max_completion_tokens")).or(get_u32(obj.get("max_tokens")));
    req.temperature = get_f32(obj.get("temperature"));
    req.top_p = get_f32(obj.get("top_p"));
    req.stop = stop_list(obj.get("stop"));
    req.stream = obj.get("stream").and_then(Value::as_bool).unwrap_or(false);
    req.thinking = get_str(obj.get("reasoning_effort"))
        .and_then(effort_to_budget)
        .map(|budget_tokens| ThinkingConfig { budget_tokens });

    for (k, v) in obj {
        if !KNOWN_FIELDS.contains(&k.as_str()) {
            req.extra.insert(k.clone(), v.clone());
        }
    }
    Ok(req)
}

fn decode_messages(msgs: &[Value], req: &mut ChatRequest) -> Result<()> {
    // True while the last IR message was built from `role: tool` messages, so
    // consecutive tool messages merge into one user message.
    let mut last_was_tool = false;
    for m in msgs {
        let role = get_str(m.get("role"))
            .ok_or_else(|| TranslateError::Invalid("message without role".into()))?;
        match role {
            "system" | "developer" => {
                for p in decode_content(m.get("content")) {
                    if matches!(p, ContentPart::Text { .. }) {
                        req.system.push(p);
                    }
                }
                last_was_tool = false;
            }
            "user" => {
                let content = decode_content(m.get("content"));
                // A user turn right after tool results joins them (IR keeps
                // the Anthropic shape: tool results first, then user text).
                match req.messages.last_mut() {
                    Some(last) if last_was_tool => last.content.extend(content),
                    _ => req.messages.push(Message {
                        role: Role::User,
                        content,
                    }),
                }
                last_was_tool = false;
            }
            "assistant" => {
                let mut content = Vec::new();
                for key in ["reasoning_content", "reasoning"] {
                    if let Some(r) = get_str(m.get(key)).filter(|r| !r.is_empty()) {
                        content.push(ContentPart::Thinking {
                            text: r.to_string(),
                            signature: None,
                        });
                        break;
                    }
                }
                content.extend(decode_content(m.get("content")));
                if let Some(calls) = m.get("tool_calls").and_then(Value::as_array) {
                    for c in calls {
                        let f = c.get("function").cloned().unwrap_or(Value::Null);
                        let input = match f.get("arguments") {
                            Some(Value::String(s)) => parse_args(s),
                            Some(Value::Null) | None => json!({}),
                            Some(other) => other.clone(),
                        };
                        content.push(ContentPart::ToolUse {
                            id: get_str(c.get("id"))
                                .map(str::to_string)
                                .unwrap_or_else(tool_call_id),
                            name: get_str(f.get("name")).unwrap_or_default().to_string(),
                            input,
                            cache_control: None,
                        });
                    }
                }
                req.messages.push(Message {
                    role: Role::Assistant,
                    content,
                });
                last_was_tool = false;
            }
            "tool" | "function" => {
                let id = get_str(m.get("tool_call_id"))
                    .or_else(|| get_str(m.get("name")))
                    .unwrap_or_default()
                    .to_string();
                let part = ContentPart::ToolResult {
                    tool_use_id: id,
                    content: decode_content(m.get("content")),
                    is_error: false,
                    cache_control: None,
                };
                match req.messages.last_mut() {
                    Some(last) if last_was_tool => last.content.push(part),
                    _ => req.messages.push(Message {
                        role: Role::User,
                        content: vec![part],
                    }),
                }
                last_was_tool = true;
            }
            other => {
                return Err(TranslateError::Invalid(format!(
                    "unknown message role `{other}`"
                )))
            }
        }
    }
    Ok(())
}

/// OpenAI `content`: string, array of parts, or null.
fn decode_content(v: Option<&Value>) -> Vec<ContentPart> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => vec![ContentPart::text(s.clone())],
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| match get_str(p.get("type")) {
                Some("text") | Some("input_text") => get_str(p.get("text"))
                    .filter(|t| !t.is_empty())
                    .map(ContentPart::text),
                Some("image_url") => {
                    let url = match p.get("image_url") {
                        Some(Value::String(s)) => Some(s.as_str()),
                        Some(o) => get_str(o.get("url")),
                        None => None,
                    }?;
                    Some(image_from_url(url))
                }
                Some("refusal") => get_str(p.get("refusal")).map(ContentPart::text),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Direct-OpenAI reasoning models reject `max_tokens` and sampling params.
fn is_reasoning_model(model: &str) -> bool {
    !model.contains('/')
        && (model.starts_with("o1")
            || model.starts_with("o3")
            || model.starts_with("o4")
            || model.starts_with("gpt-5"))
}

pub(crate) fn encode_request(req: &ChatRequest, upstream_model: &str) -> Result<Value> {
    let mut body = Map::new();
    body.insert("model".into(), json!(upstream_model));

    let mut messages: Vec<Value> = Vec::new();
    if !req.system.is_empty() {
        messages.push(json!({"role": "system", "content": join_text(&req.system, "\n\n")}));
    }
    for m in &req.messages {
        match m.role {
            Role::User => encode_user(m, &mut messages),
            Role::Assistant => encode_assistant(m, &mut messages),
        }
    }
    body.insert("messages".into(), Value::Array(messages));

    let reasoning = is_reasoning_model(upstream_model);
    if let Some(mt) = req.max_tokens {
        let key = if reasoning {
            "max_completion_tokens"
        } else {
            "max_tokens"
        };
        body.insert(key.into(), json!(mt));
    }
    if !reasoning {
        if let Some(t) = req.temperature {
            body.insert("temperature".into(), crate::util::f32_json(t));
        }
        if let Some(p) = req.top_p {
            body.insert("top_p".into(), crate::util::f32_json(p));
        }
    }
    if !req.stop.is_empty() {
        body.insert("stop".into(), json!(req.stop));
    }
    if req.stream {
        body.insert("stream".into(), json!(true));
        body.insert("stream_options".into(), json!({"include_usage": true}));
    }
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                let mut f = Map::new();
                f.insert("name".into(), json!(t.name));
                if let Some(d) = &t.description {
                    f.insert("description".into(), json!(d));
                }
                f.insert("parameters".into(), t.input_schema.clone());
                json!({"type": "function", "function": f})
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
        if let Some(tc) = &req.tool_choice {
            let v = match tc {
                ToolChoice::Auto => json!("auto"),
                ToolChoice::Any => json!("required"),
                ToolChoice::None => json!("none"),
                ToolChoice::Tool { name } => {
                    json!({"type": "function", "function": {"name": name}})
                }
            };
            body.insert("tool_choice".into(), v);
        }
    }
    if let Some(th) = &req.thinking {
        if reasoning || req.source_format == Some(WireFormat::OpenaiChat) {
            body.insert(
                "reasoning_effort".into(),
                json!(budget_to_effort(th.budget_tokens)),
            );
        }
    }
    merge_extra(&mut body, req, WireFormat::OpenaiChat);
    Ok(Value::Object(body))
}

fn user_part(p: &ContentPart) -> Option<Value> {
    match p {
        ContentPart::Text { text, .. } => Some(json!({"type": "text", "text": text})),
        ContentPart::Image { source, .. } => {
            Some(json!({"type": "image_url", "image_url": {"url": image_to_url(source)}}))
        }
        _ => None,
    }
}

fn encode_user(m: &Message, out: &mut Vec<Value>) {
    let mut rest: Vec<&ContentPart> = Vec::new();
    // Images returned by tools cannot go into `role: tool` messages; they are
    // forwarded in the following user message instead.
    let mut tool_images: Vec<&ContentPart> = Vec::new();
    for p in &m.content {
        match p {
            ContentPart::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } => {
                let mut text = join_text(content, "\n");
                if *is_error && !text.starts_with("Error") {
                    text = format!("Error: {text}");
                }
                out.push(json!({"role": "tool", "tool_call_id": tool_use_id, "content": text}));
                tool_images.extend(
                    content
                        .iter()
                        .filter(|c| matches!(c, ContentPart::Image { .. })),
                );
            }
            ContentPart::Text { .. } | ContentPart::Image { .. } => rest.push(p),
            _ => {}
        }
    }
    let parts: Vec<&ContentPart> = tool_images.into_iter().chain(rest).collect();
    if parts.is_empty() {
        return;
    }
    let content = match parts.as_slice() {
        [ContentPart::Text { text, .. }] => json!(text),
        _ => Value::Array(parts.iter().filter_map(|p| user_part(p)).collect()),
    };
    out.push(json!({"role": "user", "content": content}));
}

fn encode_assistant(m: &Message, out: &mut Vec<Value>) {
    let text = join_text(&m.content, "\n");
    let calls: Vec<Value> = m
        .content
        .iter()
        .filter_map(|p| match p {
            ContentPart::ToolUse {
                id, name, input, ..
            } => Some(json!({
                "id": id,
                "type": "function",
                "function": {"name": name, "arguments": input.to_string()},
            })),
            _ => None,
        })
        .collect();
    if text.is_empty() && calls.is_empty() {
        return;
    }
    let mut msg = Map::new();
    msg.insert("role".into(), json!("assistant"));
    msg.insert(
        "content".into(),
        if text.is_empty() {
            Value::Null
        } else {
            json!(text)
        },
    );
    if !calls.is_empty() {
        msg.insert("tool_calls".into(), Value::Array(calls));
    }
    out.push(Value::Object(msg));
}

// --------------------------------------------------------------- response

pub(crate) fn map_finish_reason(s: &str) -> StopReason {
    match s {
        "length" => StopReason::MaxTokens,
        "tool_calls" | "function_call" => StopReason::ToolUse,
        "content_filter" => StopReason::ContentFilter,
        "error" => StopReason::Error,
        _ => StopReason::EndTurn,
    }
}

pub(crate) fn finish_reason_str(r: StopReason) -> &'static str {
    match r {
        StopReason::EndTurn | StopReason::StopSequence | StopReason::Error => "stop",
        StopReason::MaxTokens => "length",
        StopReason::ToolUse => "tool_calls",
        StopReason::ContentFilter => "content_filter",
    }
}

pub(crate) fn decode_usage(u: &Value) -> Usage {
    let prompt = get_u64(u.get("prompt_tokens"));
    let cached = u
        .pointer("/prompt_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .or_else(|| u.get("prompt_cache_hit_tokens").and_then(Value::as_u64))
        .unwrap_or(0);
    Usage {
        input_tokens: prompt.saturating_sub(cached),
        output_tokens: get_u64(u.get("completion_tokens")),
        cache_read_tokens: cached,
        cache_write_tokens: 0,
    }
}

pub(crate) fn encode_usage(u: &Usage) -> Value {
    let prompt = u.input_tokens + u.cache_read_tokens + u.cache_write_tokens;
    json!({
        "prompt_tokens": prompt,
        "completion_tokens": u.output_tokens,
        "total_tokens": prompt + u.output_tokens,
        "prompt_tokens_details": {"cached_tokens": u.cache_read_tokens},
    })
}

pub(crate) fn decode_response(body: &Value) -> Result<ChatResponse> {
    let choice = body
        .pointer("/choices/0")
        .ok_or_else(|| TranslateError::Invalid("response has no choices".into()))?;
    let msg = choice.get("message").cloned().unwrap_or(Value::Null);
    let mut content = Vec::new();
    for key in ["reasoning_content", "reasoning"] {
        if let Some(r) = get_str(msg.get(key)).filter(|r| !r.is_empty()) {
            content.push(ContentPart::Thinking {
                text: r.to_string(),
                signature: None,
            });
            break;
        }
    }
    content.extend(decode_content(msg.get("content")));
    let mut has_tools = false;
    if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
        for c in calls {
            has_tools = true;
            let input = match c.pointer("/function/arguments") {
                Some(Value::String(s)) => parse_args(s),
                Some(Value::Null) | None => json!({}),
                Some(other) => other.clone(),
            };
            content.push(ContentPart::ToolUse {
                id: get_str(c.get("id"))
                    .map(str::to_string)
                    .unwrap_or_else(tool_call_id),
                name: get_str(c.pointer("/function/name"))
                    .unwrap_or_default()
                    .to_string(),
                input,
                cache_control: None,
            });
        }
    }
    let mut stop_reason = map_finish_reason(get_str(choice.get("finish_reason")).unwrap_or("stop"));
    if has_tools && stop_reason == StopReason::EndTurn {
        stop_reason = StopReason::ToolUse;
    }
    Ok(ChatResponse {
        id: get_str(body.get("id"))
            .map(str::to_string)
            .unwrap_or_else(|| format!("chatcmpl-{}", crate::util::short_id())),
        model: get_str(body.get("model")).unwrap_or_default().to_string(),
        content,
        stop_reason,
        usage: body.get("usage").map(decode_usage).unwrap_or_default(),
    })
}

pub(crate) fn encode_response(resp: &ChatResponse) -> Value {
    let text = join_text(&resp.content, "");
    let calls: Vec<Value> = resp
        .content
        .iter()
        .filter_map(|p| match p {
            ContentPart::ToolUse {
                id, name, input, ..
            } => Some(json!({
                "id": id,
                "type": "function",
                "function": {"name": name, "arguments": input.to_string()},
            })),
            _ => None,
        })
        .collect();
    let mut msg = Map::new();
    msg.insert("role".into(), json!("assistant"));
    msg.insert(
        "content".into(),
        if text.is_empty() && !calls.is_empty() {
            Value::Null
        } else {
            json!(text)
        },
    );
    let reasoning: String = resp
        .content
        .iter()
        .filter_map(|p| match p {
            ContentPart::Thinking { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if !reasoning.is_empty() {
        msg.insert("reasoning_content".into(), json!(reasoning));
    }
    if !calls.is_empty() {
        msg.insert("tool_calls".into(), Value::Array(calls));
    }
    json!({
        "id": resp.id,
        "object": "chat.completion",
        "created": now_unix(),
        "model": resp.model,
        "choices": [{
            "index": 0,
            "message": msg,
            "logprobs": null,
            "finish_reason": finish_reason_str(resp.stop_reason),
        }],
        "usage": encode_usage(&resp.usage),
    })
}
