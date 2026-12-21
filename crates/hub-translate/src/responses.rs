//! OpenAI Responses API (`POST /v1/responses`) ⇄ IR. Client side only (ADR-006).
//!
//! Sources of truth:
//! - API reference: <https://platform.openai.com/docs/api-reference/responses>
//! - Streaming events: <https://platform.openai.com/docs/api-reference/responses-streaming>
//! - Generated SDK types (mirror of the OpenAPI spec):
//!   <https://github.com/openai/openai-python/tree/main/src/openai/types/responses>
//! - What Codex CLI actually sends and parses:
//!   <https://github.com/openai/codex/blob/main/codex-rs/codex-api/src/common.rs> (`ResponsesApiRequest`),
//!   <https://github.com/openai/codex/blob/main/codex-rs/protocol/src/models.rs> (`ResponseItem`),
//!   <https://github.com/openai/codex/blob/main/codex-rs/tools/src/responses_api.rs> (tool specs),
//!   <https://github.com/openai/codex/blob/main/codex-rs/codex-api/src/sse/responses.rs> (SSE parser).
//!
//! The hub is stateless: `store` is ignored and `previous_response_id`,
//! `conversation`, `background` and `item_reference` are rejected. Hosted
//! tools (web search, file search, computer use, ...) are dropped and listed in
//! [`ResponsesContext::dropped_tools`].
//!
//! Tool names: Codex groups tools in `namespace` tools and marks freeform
//! tools as `custom`. The IR only knows flat JSON-schema tools, so namespaced
//! tools are flattened (`namespace` + name) and freeform tools become a
//! function with one string argument `input`. [`ResponsesContext`] remembers
//! the mapping so output items are emitted with their original shape
//! (`function_call` + `namespace`, or `custom_tool_call` + `input`).

use std::collections::{BTreeMap, HashMap};

use hub_ir::{
    ChatRequest, ChatResponse, ContentPart, Message, Role, StopReason, StreamEvent, ThinkingConfig,
    Tool, ToolChoice, Usage,
};
use serde_json::{json, Map, Value};

use crate::util::{
    effort_to_budget, get_f32, get_str, get_u32, image_from_url, now_unix, parse_args, short_id,
};
use crate::{Result, TranslateError};

const KNOWN_FIELDS: &[&str] = &[
    "model",
    "input",
    "instructions",
    "tools",
    "tool_choice",
    "parallel_tool_calls",
    "max_output_tokens",
    "temperature",
    "top_p",
    "stream",
    "stream_options",
    "reasoning",
    "store",
    "include",
    "prompt_cache_key",
    "previous_response_id",
    "conversation",
    "background",
    "text",
    "truncation",
    "metadata",
    "user",
    "service_tier",
];

/// Codex's default namespace for top-level tools
/// (`codex-rs/protocol/src/tool_name.rs`, `DEFAULT_FUNCTION_NAMESPACE`).
const DEFAULT_NAMESPACE: &str = "functions";

/// Prefix of the opaque `encrypted_content` 9AIHub puts on reasoning items so
/// signed thinking (Anthropic) survives a stateless round trip through the
/// client.
const REASONING_BLOB_PREFIX: &str = "9aihub-r1:";

// ---------------------------------------------------------------- context

/// How an IR tool name maps back to a Responses tool.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ToolOrigin {
    Function {
        namespace: Option<String>,
        name: String,
    },
    Custom {
        namespace: Option<String>,
        name: String,
    },
}

/// Request-derived facts the Responses encoders need: which IR tool names
/// are freeform (`custom`) or namespaced tools, and which hosted tools were
/// dropped. Build it with [`ResponsesContext::from_request`].
#[derive(Debug, Clone, Default)]
pub struct ResponsesContext {
    tools: HashMap<String, ToolOrigin>,
    /// Hosted/built-in tool types removed from the request (e.g. `web_search`).
    pub dropped_tools: Vec<String>,
}

impl ResponsesContext {
    /// Scan a Responses request body (`tools` and `additional_tools` input
    /// items). Never fails: unknown shapes are ignored.
    pub fn from_request(body: &Value) -> Self {
        let mut ctx = ResponsesContext::default();
        let mut sink = Vec::new();
        if let Some(tools) = body.get("tools").and_then(Value::as_array) {
            decode_tools(tools, None, &mut sink, &mut ctx);
        }
        if let Some(items) = body.get("input").and_then(Value::as_array) {
            for it in items {
                if get_str(it.get("type")) == Some("additional_tools") {
                    if let Some(tools) = it.get("tools").and_then(Value::as_array) {
                        decode_tools(tools, None, &mut sink, &mut ctx);
                    }
                }
            }
        }
        ctx
    }

    fn origin(&self, flat: &str) -> ToolOrigin {
        self.tools
            .get(flat)
            .cloned()
            .unwrap_or_else(|| ToolOrigin::Function {
                namespace: None,
                name: flat.to_string(),
            })
    }

    fn is_custom(&self, flat: &str) -> bool {
        matches!(self.tools.get(flat), Some(ToolOrigin::Custom { .. }))
    }
}

/// IR name for a (possibly namespaced) tool. Codex joins namespace and name
/// directly (`ToolName` Display); namespaces normally end in `_`.
fn flat_name(namespace: Option<&str>, name: &str) -> String {
    match namespace.map(str::trim).filter(|n| !n.is_empty()) {
        None | Some(DEFAULT_NAMESPACE) => name.to_string(),
        Some(ns) if ns.ends_with('_') || ns.ends_with('-') => format!("{ns}{name}"),
        Some(ns) => format!("{ns}__{name}"),
    }
}

fn freeform_schema(t: &Value) -> Value {
    let mut desc =
        String::from("Raw input for this freeform tool, as plain text (not JSON-encoded).");
    if let Some(f) = t.get("format") {
        if get_str(f.get("type")) == Some("grammar") {
            let syntax = get_str(f.get("syntax")).unwrap_or("lark");
            if let Some(def) = get_str(f.get("definition")) {
                desc.push_str(&format!(
                    " It must match this {syntax} grammar exactly:\n{def}"
                ));
            }
        }
    }
    json!({
        "type": "object",
        "properties": {"input": {"type": "string", "description": desc}},
        "required": ["input"],
        "additionalProperties": false,
    })
}

/// Decode `tools` (function, custom, namespace) into IR tools; hosted tools
/// are recorded in `ctx.dropped_tools`.
fn decode_tools(
    tools: &[Value],
    ns: Option<&str>,
    out: &mut Vec<Tool>,
    ctx: &mut ResponsesContext,
) {
    for t in tools {
        let ty = get_str(t.get("type")).unwrap_or("function");
        match ty {
            "function" | "custom" => {
                let Some(name) = get_str(t.get("name")).filter(|n| !n.is_empty()) else {
                    continue;
                };
                let flat = flat_name(ns, name);
                let namespace = ns
                    .filter(|n| !n.is_empty() && *n != DEFAULT_NAMESPACE)
                    .map(str::to_string);
                let (schema, origin) = if ty == "custom" {
                    (
                        freeform_schema(t),
                        ToolOrigin::Custom {
                            namespace,
                            name: name.to_string(),
                        },
                    )
                } else {
                    (
                        t.get("parameters")
                            .filter(|p| !p.is_null())
                            .cloned()
                            .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                        ToolOrigin::Function {
                            namespace,
                            name: name.to_string(),
                        },
                    )
                };
                if ctx.tools.contains_key(&flat) {
                    continue;
                }
                ctx.tools.insert(flat.clone(), origin);
                out.push(Tool::new(
                    flat,
                    get_str(t.get("description"))
                        .filter(|d| !d.is_empty())
                        .map(str::to_string),
                    schema,
                ));
            }
            "namespace" => {
                let inner_ns = get_str(t.get("name"));
                if let Some(inner) = t.get("tools").and_then(Value::as_array) {
                    decode_tools(inner, inner_ns, out, ctx);
                }
            }
            other => {
                if !ctx.dropped_tools.iter().any(|d| d == other) {
                    ctx.dropped_tools.push(other.to_string());
                }
            }
        }
    }
}

// ---------------------------------------------------------------- request

fn invalid(msg: impl Into<String>) -> TranslateError {
    TranslateError::Invalid(msg.into())
}

/// Text and image parts of a message / tool output content array.
fn decode_parts(content: Option<&Value>) -> Vec<ContentPart> {
    match content {
        Some(Value::String(s)) if !s.is_empty() => vec![ContentPart::text(s.clone())],
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| match get_str(p.get("type")) {
                Some("input_text" | "output_text" | "text" | "summary_text") => {
                    get_str(p.get("text"))
                        .filter(|t| !t.is_empty())
                        .map(ContentPart::text)
                }
                Some("refusal") => get_str(p.get("refusal")).map(ContentPart::text),
                Some("input_image") => {
                    let url = match p.get("image_url") {
                        Some(Value::String(s)) => Some(s.as_str()),
                        Some(o) => get_str(o.get("url")),
                        None => None,
                    }?;
                    Some(image_from_url(url))
                }
                // input_file / input_audio / file_id images: not supported.
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Hex-encoded JSON blob for a reasoning item's `encrypted_content`.
fn reasoning_blob(v: &Value) -> String {
    let raw = v.to_string();
    let mut s = String::with_capacity(REASONING_BLOB_PREFIX.len() + raw.len() * 2);
    s.push_str(REASONING_BLOB_PREFIX);
    for b in raw.bytes() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn parse_reasoning_blob(s: &str) -> Option<Value> {
    let hex = s.strip_prefix(REASONING_BLOB_PREFIX)?;
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect();
    serde_json::from_slice(&bytes?).ok()
}

/// A `reasoning` input item → IR thinking. Our own blobs restore signed or
/// redacted thinking; OpenAI's encrypted content cannot be used by other
/// providers and is dropped, as are summaries (they are not the reasoning).
fn decode_reasoning(it: &Value) -> Option<ContentPart> {
    if let Some(blob) = get_str(it.get("encrypted_content")).and_then(parse_reasoning_blob) {
        if let Some(data) = get_str(blob.get("redacted")) {
            return Some(ContentPart::RedactedThinking {
                data: data.to_string(),
            });
        }
        return Some(ContentPart::Thinking {
            text: get_str(blob.get("text")).unwrap_or_default().to_string(),
            signature: get_str(blob.get("signature")).map(str::to_string),
        });
    }
    let text: String = it
        .get("content")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .filter(|p| get_str(p.get("type")) == Some("reasoning_text"))
                .filter_map(|p| get_str(p.get("text")))
                .collect()
        })
        .unwrap_or_default();
    (!text.is_empty()).then_some(ContentPart::Thinking {
        text,
        signature: None,
    })
}

/// Builds IR messages from input items, merging adjacent assistant items
/// and adjacent tool outputs.
#[derive(Default)]
struct Builder {
    messages: Vec<Message>,
    /// The last user message holds tool results (later user text joins it).
    last_was_tool: bool,
}

impl Builder {
    fn assistant(&mut self, part: ContentPart) {
        match self.messages.last_mut() {
            Some(m) if m.role == Role::Assistant => m.content.push(part),
            _ => self.messages.push(Message {
                role: Role::Assistant,
                content: vec![part],
            }),
        }
        self.last_was_tool = false;
    }

    fn assistant_text(&mut self, parts: Vec<ContentPart>) {
        for p in parts {
            self.assistant(p);
        }
    }

    fn user(&mut self, parts: Vec<ContentPart>) {
        if parts.is_empty() {
            return;
        }
        match self.messages.last_mut() {
            Some(m) if self.last_was_tool && m.role == Role::User => m.content.extend(parts),
            _ => self.messages.push(Message {
                role: Role::User,
                content: parts,
            }),
        }
        self.last_was_tool = false;
    }

    fn tool_result(&mut self, part: ContentPart) {
        match self.messages.last_mut() {
            Some(m) if self.last_was_tool && m.role == Role::User => m.content.push(part),
            _ => self.messages.push(Message {
                role: Role::User,
                content: vec![part],
            }),
        }
        self.last_was_tool = true;
    }
}

/// `function_call_output.output`: a string or an array of content parts.
fn decode_tool_output(it: &Value) -> Vec<ContentPart> {
    match it.get("output") {
        Some(Value::String(s)) => vec![ContentPart::text(s.clone())],
        Some(v @ Value::Array(_)) => decode_parts(Some(v)),
        Some(Value::Null) | None => Vec::new(),
        Some(other) => vec![ContentPart::text(other.to_string())],
    }
}

pub(crate) fn decode_request(body: &Value) -> Result<ChatRequest> {
    let obj = body
        .as_object()
        .ok_or_else(|| invalid("request body must be a JSON object"))?;

    if obj
        .get("previous_response_id")
        .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
    {
        return Err(invalid(
            "`previous_response_id` is not supported: 9AIHub's /v1/responses is stateless. \
             Send the full conversation in `input` (with `store: false`)",
        ));
    }
    if obj.get("conversation").is_some_and(|v| !v.is_null()) {
        return Err(invalid(
            "`conversation` is not supported: 9AIHub's /v1/responses is stateless. \
             Send the full conversation in `input`",
        ));
    }
    if obj.get("background").and_then(Value::as_bool) == Some(true) {
        return Err(invalid(
            "`background: true` is not supported by 9AIHub's /v1/responses",
        ));
    }

    let mut req = ChatRequest {
        model: get_str(obj.get("model")).unwrap_or_default().to_string(),
        ..Default::default()
    };
    if let Some(ins) = get_str(obj.get("instructions")).filter(|s| !s.is_empty()) {
        req.system.push(ContentPart::text(ins));
    }

    let mut ctx = ResponsesContext::default();
    if let Some(tools) = obj.get("tools").and_then(Value::as_array) {
        decode_tools(tools, None, &mut req.tools, &mut ctx);
    }

    let mut b = Builder::default();
    match obj.get("input") {
        Some(Value::String(s)) => b.user(vec![ContentPart::text(s.clone())]),
        Some(Value::Array(items)) => {
            for it in items {
                decode_item(it, &mut b, &mut req, &mut ctx)?;
            }
        }
        Some(Value::Null) | None => {}
        Some(_) => return Err(invalid("`input` must be a string or an array of items")),
    }
    req.messages = b.messages;
    if req.messages.is_empty() {
        return Err(invalid("`input` must contain at least one message"));
    }

    req.tool_choice = match obj.get("tool_choice") {
        Some(Value::String(s)) => match s.as_str() {
            "none" => Some(ToolChoice::None),
            "required" => Some(ToolChoice::Any),
            "auto" => Some(ToolChoice::Auto),
            _ => None,
        },
        Some(v @ Value::Object(_)) => match get_str(v.get("type")) {
            Some("function" | "custom") => get_str(v.get("name")).map(|n| ToolChoice::Tool {
                name: flat_name(get_str(v.get("namespace")), n),
            }),
            Some("allowed_tools") => match get_str(v.get("mode")) {
                Some("required") => Some(ToolChoice::Any),
                _ => Some(ToolChoice::Auto),
            },
            _ => Some(ToolChoice::Auto),
        },
        _ => None,
    };
    // A forced tool that was dropped (hosted) or unknown cannot be honoured.
    if let Some(ToolChoice::Tool { name }) = &req.tool_choice {
        if !req.tools.iter().any(|t| &t.name == name) {
            req.tool_choice = Some(ToolChoice::Auto);
        }
    }

    req.max_tokens = get_u32(obj.get("max_output_tokens"));
    req.temperature = get_f32(obj.get("temperature"));
    req.top_p = get_f32(obj.get("top_p"));
    req.stream = obj.get("stream").and_then(Value::as_bool).unwrap_or(false);
    req.thinking = obj
        .get("reasoning")
        .and_then(|r| get_str(r.get("effort")))
        .and_then(|e| match e {
            "xhigh" => Some(32768),
            other => effort_to_budget(other),
        })
        .map(|budget_tokens| ThinkingConfig { budget_tokens });

    for (k, v) in obj {
        if !KNOWN_FIELDS.contains(&k.as_str()) {
            req.extra.insert(k.clone(), v.clone());
        }
    }
    Ok(req)
}

fn decode_item(
    it: &Value,
    b: &mut Builder,
    req: &mut ChatRequest,
    ctx: &mut ResponsesContext,
) -> Result<()> {
    // Easy input messages may omit `type`.
    let ty = get_str(it.get("type")).unwrap_or(if it.get("role").is_some() {
        "message"
    } else {
        ""
    });
    match ty {
        "message" => {
            let role = get_str(it.get("role")).unwrap_or("user");
            let parts = decode_parts(it.get("content"));
            match role {
                "assistant" => b.assistant_text(parts),
                // Instructions before the conversation are the system prompt;
                // later ones stay in place as user turns.
                "system" | "developer" if b.messages.is_empty() => req.system.extend(
                    parts
                        .into_iter()
                        .filter(|p| matches!(p, ContentPart::Text { .. })),
                ),
                "user" | "system" | "developer" => b.user(parts),
                other => return Err(invalid(format!("unknown message role `{other}`"))),
            }
        }
        "function_call" => {
            let name = get_str(it.get("name")).unwrap_or_default();
            let input = match it.get("arguments") {
                Some(Value::String(s)) => parse_args(s),
                Some(Value::Null) | None => json!({}),
                Some(other) => other.clone(),
            };
            b.assistant(ContentPart::tool_use(
                call_id_of(it),
                flat_name(get_str(it.get("namespace")), name),
                input,
            ));
        }
        "custom_tool_call" => {
            let name = get_str(it.get("name")).unwrap_or_default();
            let input = get_str(it.get("input")).unwrap_or_default();
            b.assistant(ContentPart::tool_use(
                call_id_of(it),
                flat_name(get_str(it.get("namespace")), name),
                json!({ "input": input }),
            ));
        }
        "local_shell_call" => {
            b.assistant(ContentPart::tool_use(
                call_id_of(it),
                "local_shell",
                it.get("action").cloned().unwrap_or_else(|| json!({})),
            ));
        }
        "function_call_output" | "custom_tool_call_output" | "local_shell_call_output" => {
            b.tool_result(ContentPart::tool_result(
                call_id_of(it),
                decode_tool_output(it),
                false,
            ));
        }
        "reasoning" => {
            if let Some(p) = decode_reasoning(it) {
                b.assistant(p);
            }
        }
        "additional_tools" => {
            if let Some(tools) = it.get("tools").and_then(Value::as_array) {
                decode_tools(tools, None, &mut req.tools, ctx);
            }
        }
        "item_reference" => {
            return Err(invalid(
                "`item_reference` input items are not supported: 9AIHub's /v1/responses is \
                 stateless. Send the full items instead",
            ))
        }
        // Hosted tool calls, compaction and other server-side items carry
        // nothing another provider can use.
        _ => {}
    }
    Ok(())
}

fn call_id_of(it: &Value) -> String {
    get_str(it.get("call_id"))
        .or_else(|| get_str(it.get("id")))
        .unwrap_or_default()
        .to_string()
}

// --------------------------------------------------------------- response

fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", short_id())
}

pub(crate) fn encode_usage(u: &Usage) -> Value {
    let input = u.input_tokens + u.cache_read_tokens + u.cache_write_tokens;
    json!({
        "input_tokens": input,
        "input_tokens_details": {
            "cached_tokens": u.cache_read_tokens,
            "cache_write_tokens": u.cache_write_tokens,
        },
        "output_tokens": u.output_tokens,
        "output_tokens_details": {"reasoning_tokens": 0},
        "total_tokens": input + u.output_tokens,
    })
}

fn output_text(text: &str) -> Value {
    json!({"type": "output_text", "text": text, "annotations": [], "logprobs": []})
}

fn message_item(id: &str, texts: &[String], status: &str) -> Value {
    json!({
        "type": "message",
        "id": id,
        "status": status,
        "role": "assistant",
        "content": texts.iter().map(|t| output_text(t)).collect::<Vec<_>>(),
    })
}

fn reasoning_item(id: &str, text: &str, signature: Option<&str>, redacted: Option<&str>) -> Value {
    let mut item = Map::new();
    item.insert("type".into(), json!("reasoning"));
    item.insert("id".into(), json!(id));
    item.insert("summary".into(), json!([]));
    if !text.is_empty() {
        item.insert(
            "content".into(),
            json!([{"type": "reasoning_text", "text": text}]),
        );
    }
    let blob = match (redacted, signature.filter(|s| !s.is_empty())) {
        (Some(data), _) => Some(reasoning_blob(&json!({ "redacted": data }))),
        (None, Some(sig)) => Some(reasoning_blob(&json!({"text": text, "signature": sig}))),
        _ => None,
    };
    item.insert("encrypted_content".into(), json!(blob));
    Value::Object(item)
}

/// Raw input text of a freeform tool call from the IR tool input.
fn custom_input(input: &Value) -> String {
    match input {
        Value::String(s) => s.clone(),
        Value::Object(o) => match o.get("input") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None if o.is_empty() => String::new(),
            None => input.to_string(),
        },
        other => other.to_string(),
    }
}

fn tool_item(
    ctx: &ResponsesContext,
    id: Option<&str>,
    call_id: &str,
    flat: &str,
    args: &str,
    status: &str,
) -> Value {
    let mut item = Map::new();
    match ctx.origin(flat) {
        ToolOrigin::Custom { namespace, name } => {
            // `custom_tool_call` items have no `status` field.
            item.insert("type".into(), json!("custom_tool_call"));
            item.insert(
                "id".into(),
                json!(id.map(str::to_string).unwrap_or_else(|| new_id("ctc"))),
            );
            item.insert("call_id".into(), json!(call_id));
            item.insert("name".into(), json!(name));
            if let Some(ns) = namespace {
                item.insert("namespace".into(), json!(ns));
            }
            let input = if args.trim().is_empty() {
                String::new()
            } else {
                custom_input(&parse_args(args))
            };
            item.insert("input".into(), json!(input));
        }
        ToolOrigin::Function { namespace, name } => {
            item.insert("type".into(), json!("function_call"));
            item.insert(
                "id".into(),
                json!(id.map(str::to_string).unwrap_or_else(|| new_id("fc"))),
            );
            item.insert("status".into(), json!(status));
            item.insert("call_id".into(), json!(call_id));
            item.insert("name".into(), json!(name));
            if let Some(ns) = namespace {
                item.insert("namespace".into(), json!(ns));
            }
            let args = if args.trim().is_empty() { "{}" } else { args };
            item.insert("arguments".into(), json!(args));
        }
    }
    Value::Object(item)
}

/// `status` and `incomplete_details` for a stop reason.
fn terminal_status(r: StopReason) -> (&'static str, Value) {
    match r {
        StopReason::MaxTokens => ("incomplete", json!({"reason": "max_output_tokens"})),
        StopReason::ContentFilter => ("incomplete", json!({"reason": "content_filter"})),
        _ => ("completed", Value::Null),
    }
}

/// Lifecycle fields of a `response` object.
struct Outcome<'a> {
    status: &'a str,
    incomplete: Value,
    error: Value,
}

impl<'a> Outcome<'a> {
    fn of(status: &'a str) -> Self {
        Outcome {
            status,
            incomplete: Value::Null,
            error: Value::Null,
        }
    }
}

/// A full `response` object.
fn response_object(
    id: &str,
    created_at: u64,
    model: &str,
    outcome: Outcome<'_>,
    output: Vec<Value>,
    usage: Option<&Usage>,
) -> Value {
    let Outcome {
        status,
        incomplete,
        error,
    } = outcome;
    json!({
        "id": id,
        "object": "response",
        "created_at": created_at,
        "status": status,
        "background": false,
        "error": error,
        "incomplete_details": incomplete,
        "instructions": null,
        "max_output_tokens": null,
        "model": model,
        "output": output,
        "parallel_tool_calls": true,
        "previous_response_id": null,
        "reasoning": {"effort": null, "summary": null},
        "store": false,
        "temperature": null,
        "text": {"format": {"type": "text"}},
        "tool_choice": "auto",
        "tools": [],
        "top_p": null,
        "truncation": "disabled",
        "usage": usage.map(encode_usage),
        "user": null,
        "metadata": {},
    })
}

pub(crate) fn encode_response(resp: &ChatResponse, ctx: &ResponsesContext) -> Value {
    let mut output: Vec<Value> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    let flush = |texts: &mut Vec<String>, output: &mut Vec<Value>| {
        if !texts.is_empty() {
            output.push(message_item(&new_id("msg"), texts, "completed"));
            texts.clear();
        }
    };
    for p in &resp.content {
        match p {
            ContentPart::Text { text, .. } => texts.push(text.clone()),
            ContentPart::Thinking { text, signature } => {
                flush(&mut texts, &mut output);
                output.push(reasoning_item(
                    &new_id("rs"),
                    text,
                    signature.as_deref(),
                    None,
                ));
            }
            ContentPart::RedactedThinking { data } => {
                flush(&mut texts, &mut output);
                output.push(reasoning_item(&new_id("rs"), "", None, Some(data)));
            }
            ContentPart::ToolUse {
                id, name, input, ..
            } => {
                flush(&mut texts, &mut output);
                let args = if ctx.is_custom(name) {
                    json!({ "input": custom_input(input) }).to_string()
                } else {
                    input.to_string()
                };
                output.push(tool_item(ctx, None, id, name, &args, "completed"));
            }
            _ => {}
        }
    }
    flush(&mut texts, &mut output);
    let (status, incomplete) = terminal_status(resp.stop_reason);
    response_object(
        &new_id("resp"),
        now_unix(),
        &resp.model,
        Outcome {
            incomplete,
            ..Outcome::of(status)
        },
        output,
        Some(&resp.usage),
    )
}

// ----------------------------------------------------------------- stream

#[derive(Debug)]
enum OpenKind {
    Text {
        text: String,
    },
    Reasoning {
        text: String,
        signature: Option<String>,
    },
    Redacted {
        data: String,
    },
    Tool {
        call_id: String,
        name: String,
        args: String,
    },
}

#[derive(Debug)]
struct OpenItem {
    output_index: usize,
    item_id: String,
    kind: OpenKind,
}

/// Streaming state for one Responses SSE stream. Every event carries a
/// `sequence_number` starting at 0.
#[derive(Debug, Default)]
pub(crate) struct StreamState {
    pub(crate) ctx: ResponsesContext,
    seq: u64,
    id: String,
    model: String,
    created_at: u64,
    header_sent: bool,
    next_output: usize,
    /// Open items keyed by IR block index.
    open: BTreeMap<usize, OpenItem>,
    /// Finished output items by output index.
    done: BTreeMap<usize, Value>,
}

impl StreamState {
    fn frame(&mut self, mut data: Value) -> String {
        let ty = get_str(data.get("type")).unwrap_or_default().to_string();
        if let Some(o) = data.as_object_mut() {
            o.insert("sequence_number".into(), json!(self.seq));
        }
        self.seq += 1;
        format!("event: {ty}\ndata: {data}\n\n")
    }

    fn header(&mut self, id: &str, model: &str, out: &mut Vec<String>) {
        if self.header_sent {
            return;
        }
        self.header_sent = true;
        self.id = if id.starts_with("resp_") {
            id.to_string()
        } else {
            new_id("resp")
        };
        self.model = model.to_string();
        self.created_at = now_unix();
        let resp = response_object(
            &self.id,
            self.created_at,
            &self.model,
            Outcome::of("in_progress"),
            Vec::new(),
            None,
        );
        let f = self.frame(json!({"type": "response.created", "response": resp.clone()}));
        out.push(f);
        let f = self.frame(json!({"type": "response.in_progress", "response": resp}));
        out.push(f);
    }

    fn open(&mut self, index: usize, kind: OpenKind, out: &mut Vec<String>) {
        if self.open.contains_key(&index) {
            return;
        }
        let output_index = self.next_output;
        self.next_output += 1;
        let (item_id, item, part) = match &kind {
            OpenKind::Text { .. } => {
                let id = new_id("msg");
                let item = message_item(&id, &[], "in_progress");
                (id, item, Some(output_text("")))
            }
            OpenKind::Reasoning { .. } => {
                let id = new_id("rs");
                let item = json!({"type": "reasoning", "id": id, "summary": []});
                (
                    id,
                    item,
                    Some(json!({"type": "reasoning_text", "text": ""})),
                )
            }
            OpenKind::Redacted { .. } => {
                let id = new_id("rs");
                let item = json!({"type": "reasoning", "id": id, "summary": []});
                (id, item, None)
            }
            OpenKind::Tool { call_id, name, .. } => {
                let prefix = if self.ctx.is_custom(name) {
                    "ctc"
                } else {
                    "fc"
                };
                let id = new_id(prefix);
                let mut item = tool_item(&self.ctx, Some(&id), call_id, name, "", "in_progress");
                // Arguments start empty and arrive as deltas.
                if let Some(o) = item.as_object_mut() {
                    if o.contains_key("arguments") {
                        o.insert("arguments".into(), json!(""));
                    }
                }
                (id, item, None)
            }
        };
        let f = self.frame(json!({
            "type": "response.output_item.added",
            "output_index": output_index,
            "item": item,
        }));
        out.push(f);
        if let Some(part) = part {
            let f = self.frame(json!({
                "type": "response.content_part.added",
                "item_id": item_id,
                "output_index": output_index,
                "content_index": 0,
                "part": part,
            }));
            out.push(f);
        }
        self.open.insert(
            index,
            OpenItem {
                output_index,
                item_id,
                kind,
            },
        );
    }

    fn close(&mut self, index: usize, out: &mut Vec<String>) {
        let Some(it) = self.open.remove(&index) else {
            return;
        };
        let (oi, id) = (it.output_index, it.item_id.clone());
        let item = match it.kind {
            OpenKind::Text { text } => {
                let f = self.frame(json!({
                    "type": "response.output_text.done",
                    "item_id": id, "output_index": oi, "content_index": 0,
                    "text": text, "logprobs": [],
                }));
                out.push(f);
                let f = self.frame(json!({
                    "type": "response.content_part.done",
                    "item_id": id, "output_index": oi, "content_index": 0,
                    "part": output_text(&text),
                }));
                out.push(f);
                message_item(&id, &[text], "completed")
            }
            OpenKind::Reasoning { text, signature } => {
                let f = self.frame(json!({
                    "type": "response.reasoning_text.done",
                    "item_id": id, "output_index": oi, "content_index": 0, "text": text,
                }));
                out.push(f);
                let f = self.frame(json!({
                    "type": "response.content_part.done",
                    "item_id": id, "output_index": oi, "content_index": 0,
                    "part": {"type": "reasoning_text", "text": text},
                }));
                out.push(f);
                reasoning_item(&id, &text, signature.as_deref(), None)
            }
            OpenKind::Redacted { data } => reasoning_item(&id, "", None, Some(&data)),
            OpenKind::Tool {
                call_id,
                name,
                args,
            } => {
                let item = tool_item(&self.ctx, Some(&id), &call_id, &name, &args, "completed");
                if self.ctx.is_custom(&name) {
                    let input = get_str(item.get("input")).unwrap_or_default().to_string();
                    // The input is only known once the JSON arguments are complete.
                    if !input.is_empty() {
                        let f = self.frame(json!({
                            "type": "response.custom_tool_call_input.delta",
                            "item_id": id, "output_index": oi, "delta": input,
                        }));
                        out.push(f);
                    }
                    let f = self.frame(json!({
                        "type": "response.custom_tool_call_input.done",
                        "item_id": id, "output_index": oi, "input": input,
                    }));
                    out.push(f);
                } else {
                    let arguments = get_str(item.get("arguments")).unwrap_or("{}").to_string();
                    let f = self.frame(json!({
                        "type": "response.function_call_arguments.done",
                        "item_id": id, "output_index": oi, "arguments": arguments,
                    }));
                    out.push(f);
                }
                item
            }
        };
        let f = self.frame(json!({
            "type": "response.output_item.done",
            "output_index": oi,
            "item": item.clone(),
        }));
        out.push(f);
        self.done.insert(oi, item);
    }

    fn close_all(&mut self, out: &mut Vec<String>) {
        let mut open: Vec<(usize, usize)> = self
            .open
            .iter()
            .map(|(k, v)| (v.output_index, *k))
            .collect();
        open.sort_unstable();
        for (_, index) in open {
            self.close(index, out);
        }
    }

    /// Encode one IR event. `id`/`model` come from the outer encoder (Start
    /// or synthesized); `usage` is the latest merged usage.
    pub(crate) fn encode(
        &mut self,
        ev: &StreamEvent,
        id: &str,
        model: &str,
        usage: Option<&Usage>,
        out: &mut Vec<String>,
    ) -> bool {
        self.header(id, model, out);
        match ev {
            StreamEvent::Start { .. } | StreamEvent::Usage { .. } => {}
            StreamEvent::TextStart { index } => self.open(
                *index,
                OpenKind::Text {
                    text: String::new(),
                },
                out,
            ),
            StreamEvent::TextDelta { index, text } => {
                self.open(
                    *index,
                    OpenKind::Text {
                        text: String::new(),
                    },
                    out,
                );
                if text.is_empty() {
                    return false;
                }
                let (oi, item_id) = match self.open.get_mut(index) {
                    Some(OpenItem {
                        output_index,
                        item_id,
                        kind: OpenKind::Text { text: acc },
                    }) => {
                        acc.push_str(text);
                        (*output_index, item_id.clone())
                    }
                    _ => return false,
                };
                let f = self.frame(json!({
                    "type": "response.output_text.delta",
                    "item_id": item_id, "output_index": oi, "content_index": 0,
                    "delta": text, "logprobs": [],
                }));
                out.push(f);
            }
            StreamEvent::ThinkingStart { index } => self.open(
                *index,
                OpenKind::Reasoning {
                    text: String::new(),
                    signature: None,
                },
                out,
            ),
            StreamEvent::ThinkingDelta { index, text } => {
                self.open(
                    *index,
                    OpenKind::Reasoning {
                        text: String::new(),
                        signature: None,
                    },
                    out,
                );
                if text.is_empty() {
                    return false;
                }
                let (oi, item_id) = match self.open.get_mut(index) {
                    Some(OpenItem {
                        output_index,
                        item_id,
                        kind: OpenKind::Reasoning { text: acc, .. },
                    }) => {
                        acc.push_str(text);
                        (*output_index, item_id.clone())
                    }
                    _ => return false,
                };
                let f = self.frame(json!({
                    "type": "response.reasoning_text.delta",
                    "item_id": item_id, "output_index": oi, "content_index": 0, "delta": text,
                }));
                out.push(f);
            }
            StreamEvent::ThinkingSignature { index, signature } => {
                self.open(
                    *index,
                    OpenKind::Reasoning {
                        text: String::new(),
                        signature: None,
                    },
                    out,
                );
                if let Some(OpenItem {
                    kind: OpenKind::Reasoning { signature: s, .. },
                    ..
                }) = self.open.get_mut(index)
                {
                    s.get_or_insert_with(String::new).push_str(signature);
                }
            }
            StreamEvent::RedactedThinking { index, data } => {
                self.open(*index, OpenKind::Redacted { data: data.clone() }, out)
            }
            StreamEvent::ToolUseStart { index, id, name } => self.open(
                *index,
                OpenKind::Tool {
                    call_id: id.clone(),
                    name: name.clone(),
                    args: String::new(),
                },
                out,
            ),
            StreamEvent::ToolInputDelta {
                index,
                partial_json,
            } => {
                let (oi, item_id, custom) = match self.open.get_mut(index) {
                    Some(OpenItem {
                        output_index,
                        item_id,
                        kind: OpenKind::Tool { args, name, .. },
                    }) => {
                        args.push_str(partial_json);
                        (*output_index, item_id.clone(), self.ctx.is_custom(name))
                    }
                    _ => return false,
                };
                if !custom && !partial_json.is_empty() {
                    let f = self.frame(json!({
                        "type": "response.function_call_arguments.delta",
                        "item_id": item_id, "output_index": oi, "delta": partial_json,
                    }));
                    out.push(f);
                }
            }
            StreamEvent::BlockStop { index } => self.close(*index, out),
            StreamEvent::Stop { stop_reason } => {
                self.close_all(out);
                let (status, incomplete) = terminal_status(*stop_reason);
                let output: Vec<Value> = std::mem::take(&mut self.done).into_values().collect();
                let resp = response_object(
                    &self.id,
                    self.created_at,
                    &self.model,
                    Outcome {
                        incomplete,
                        ..Outcome::of(status)
                    },
                    output,
                    Some(&usage.copied().unwrap_or_default()),
                );
                let ty = if status == "completed" {
                    "response.completed"
                } else {
                    "response.incomplete"
                };
                let f = self.frame(json!({"type": ty, "response": resp}));
                out.push(f);
                return true;
            }
            StreamEvent::Error { message, kind } => {
                let code = match crate::stream_encode::anthropic_error_type(kind.as_deref()) {
                    "rate_limit_error" => "rate_limit_exceeded",
                    "overloaded_error" => "server_is_overloaded",
                    _ => "server_error",
                };
                let output: Vec<Value> = std::mem::take(&mut self.done).into_values().collect();
                let resp = response_object(
                    &self.id,
                    self.created_at,
                    &self.model,
                    Outcome {
                        error: json!({"code": code, "message": message}),
                        ..Outcome::of("failed")
                    },
                    output,
                    usage,
                );
                let f = self.frame(json!({"type": "response.failed", "response": resp}));
                out.push(f);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_roundtrip() {
        let v = json!({"text": "héllo", "signature": "sig=="});
        let b = reasoning_blob(&v);
        assert!(b.starts_with(REASONING_BLOB_PREFIX));
        assert_eq!(parse_reasoning_blob(&b), Some(v));
        assert_eq!(parse_reasoning_blob("gAAAAB-openai-encrypted"), None);
        assert_eq!(parse_reasoning_blob("9aihub-r1:zz"), None);
        assert_eq!(parse_reasoning_blob("9aihub-r1:abc"), None);
    }

    #[test]
    fn flat_names() {
        assert_eq!(flat_name(None, "shell"), "shell");
        assert_eq!(flat_name(Some("functions"), "shell"), "shell");
        assert_eq!(flat_name(Some("mcp__fs__"), "read"), "mcp__fs__read");
        assert_eq!(flat_name(Some("github"), "issues"), "github__issues");
    }

    #[test]
    fn custom_inputs() {
        assert_eq!(
            custom_input(&json!({"input": "*** Begin Patch"})),
            "*** Begin Patch"
        );
        assert_eq!(custom_input(&json!("raw")), "raw");
        assert_eq!(custom_input(&json!({})), "");
        assert_eq!(custom_input(&json!({"x": 1})), r#"{"x":1}"#);
    }
}
