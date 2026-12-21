//! IR stream events → client SSE frames.

use std::collections::{BTreeMap, HashMap};

use hub_ir::{StopReason, StreamEvent, Usage, WireFormat};
use serde_json::{json, Value};

use crate::util::{ensure_object, now_unix, parse_args, short_id};
use crate::{anthropic, gemini, openai, responses};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenKind {
    Text,
    Thinking,
    Tool,
}

#[derive(Debug, Default)]
pub(crate) struct EncoderState {
    id: String,
    model: String,
    created: u64,
    /// `Start` seen (or synthesized).
    started: bool,
    /// First client frame (message_start / role chunk) emitted.
    header_sent: bool,
    stopped: bool,
    usage: Option<Usage>,
    /// Anthropic: open blocks by index.
    open: BTreeMap<usize, OpenKind>,
    /// OpenAI: IR block index → tool_calls index.
    tool_idx: HashMap<usize, usize>,
    /// Gemini: buffered tool calls (name, args) by IR index.
    gem_tools: HashMap<usize, (String, String)>,
    /// OpenAI Responses: item state and sequence numbers.
    responses: responses::StreamState,
}

fn anthropic_frame(ty: &str, data: &Value) -> String {
    format!("event: {ty}\ndata: {data}\n\n")
}

fn data_frame(data: &Value) -> String {
    format!("data: {data}\n\n")
}

impl EncoderState {
    pub(crate) fn set_responses_context(&mut self, ctx: responses::ResponsesContext) {
        self.responses.ctx = ctx;
    }

    pub(crate) fn encode(&mut self, format: WireFormat, ev: &StreamEvent) -> Vec<String> {
        if self.stopped {
            return Vec::new();
        }
        if let StreamEvent::Start { id, model } = ev {
            if !self.started {
                self.started = true;
                self.id = id.clone();
                self.model = model.clone();
                self.created = now_unix();
            }
        }
        if let StreamEvent::Usage { usage } = ev {
            match &mut self.usage {
                Some(u) => u.merge_max(usage),
                None => self.usage = Some(*usage),
            }
            return Vec::new();
        }
        if !self.started {
            self.started = true;
            self.id = match format {
                WireFormat::OpenaiChat => format!("chatcmpl-{}", short_id()),
                WireFormat::OpenaiResponses => format!("resp_{}", short_id()),
                _ => format!("msg_{}", short_id()),
            };
            self.created = now_unix();
        }
        let mut out = Vec::new();
        match format {
            WireFormat::AnthropicMessages => self.encode_anthropic(ev, &mut out),
            WireFormat::OpenaiChat => self.encode_openai(ev, &mut out),
            WireFormat::Gemini => self.encode_gemini(ev, &mut out),
            WireFormat::OpenaiResponses => {
                let usage = self.usage;
                if self
                    .responses
                    .encode(ev, &self.id, &self.model, usage.as_ref(), &mut out)
                {
                    self.stopped = true;
                }
            }
        }
        out
    }

    pub(crate) fn finish(&mut self, format: WireFormat) -> Vec<String> {
        let mut out = Vec::new();
        if self.started && !self.stopped {
            let stop = StreamEvent::Stop {
                stop_reason: StopReason::EndTurn,
            };
            out.extend(self.encode(format, &stop));
        }
        if format == WireFormat::OpenaiChat {
            out.push("data: [DONE]\n\n".into());
        }
        out
    }

    // ---------------------------------------------------------- Anthropic

    fn anthropic_header(&mut self, out: &mut Vec<String>) {
        if self.header_sent {
            return;
        }
        self.header_sent = true;
        let u = self.usage.unwrap_or_default();
        let msg = json!({
            "type": "message_start",
            "message": {
                "id": self.id,
                "type": "message",
                "role": "assistant",
                "model": self.model,
                "content": [],
                "stop_reason": null,
                "stop_sequence": null,
                "usage": {
                    "input_tokens": u.input_tokens,
                    "output_tokens": u.output_tokens,
                    "cache_creation_input_tokens": u.cache_write_tokens,
                    "cache_read_input_tokens": u.cache_read_tokens,
                },
            },
        });
        out.push(anthropic_frame("message_start", &msg));
    }

    fn anthropic_open(
        &mut self,
        index: usize,
        kind: OpenKind,
        block: Value,
        out: &mut Vec<String>,
    ) {
        if self.open.contains_key(&index) {
            return;
        }
        self.open.insert(index, kind);
        out.push(anthropic_frame(
            "content_block_start",
            &json!({"type": "content_block_start", "index": index, "content_block": block}),
        ));
    }

    fn anthropic_delta(&mut self, index: usize, delta: Value, out: &mut Vec<String>) {
        out.push(anthropic_frame(
            "content_block_delta",
            &json!({"type": "content_block_delta", "index": index, "delta": delta}),
        ));
    }

    fn anthropic_stop_block(&mut self, index: usize, out: &mut Vec<String>) {
        if self.open.remove(&index).is_some() {
            out.push(anthropic_frame(
                "content_block_stop",
                &json!({"type": "content_block_stop", "index": index}),
            ));
        }
    }

    fn encode_anthropic(&mut self, ev: &StreamEvent, out: &mut Vec<String>) {
        match ev {
            StreamEvent::Start { .. } | StreamEvent::Usage { .. } => {}
            StreamEvent::TextStart { index } => {
                self.anthropic_header(out);
                self.anthropic_open(
                    *index,
                    OpenKind::Text,
                    json!({"type": "text", "text": ""}),
                    out,
                );
            }
            StreamEvent::TextDelta { index, text } => {
                self.anthropic_header(out);
                self.anthropic_open(
                    *index,
                    OpenKind::Text,
                    json!({"type": "text", "text": ""}),
                    out,
                );
                self.anthropic_delta(*index, json!({"type": "text_delta", "text": text}), out);
            }
            StreamEvent::ThinkingStart { index } => {
                self.anthropic_header(out);
                self.anthropic_open(
                    *index,
                    OpenKind::Thinking,
                    json!({"type": "thinking", "thinking": ""}),
                    out,
                );
            }
            StreamEvent::ThinkingDelta { index, text } => {
                self.anthropic_header(out);
                self.anthropic_open(
                    *index,
                    OpenKind::Thinking,
                    json!({"type": "thinking", "thinking": ""}),
                    out,
                );
                self.anthropic_delta(
                    *index,
                    json!({"type": "thinking_delta", "thinking": text}),
                    out,
                );
            }
            StreamEvent::ThinkingSignature { index, signature } => {
                self.anthropic_header(out);
                self.anthropic_open(
                    *index,
                    OpenKind::Thinking,
                    json!({"type": "thinking", "thinking": ""}),
                    out,
                );
                self.anthropic_delta(
                    *index,
                    json!({"type": "signature_delta", "signature": signature}),
                    out,
                );
            }
            StreamEvent::RedactedThinking { index, data } => {
                self.anthropic_header(out);
                self.anthropic_open(
                    *index,
                    OpenKind::Thinking,
                    json!({"type": "redacted_thinking", "data": data}),
                    out,
                );
            }
            StreamEvent::ToolUseStart { index, id, name } => {
                self.anthropic_header(out);
                self.anthropic_open(
                    *index,
                    OpenKind::Tool,
                    json!({"type": "tool_use", "id": id, "name": name, "input": {}}),
                    out,
                );
            }
            StreamEvent::ToolInputDelta {
                index,
                partial_json,
            } => {
                self.anthropic_header(out);
                self.anthropic_delta(
                    *index,
                    json!({"type": "input_json_delta", "partial_json": partial_json}),
                    out,
                );
            }
            StreamEvent::BlockStop { index } => self.anthropic_stop_block(*index, out),
            StreamEvent::Stop { stop_reason } => {
                self.anthropic_header(out);
                let open: Vec<usize> = self.open.keys().copied().collect();
                for i in open {
                    self.anthropic_stop_block(i, out);
                }
                let u = self.usage.unwrap_or_default();
                out.push(anthropic_frame(
                    "message_delta",
                    &json!({
                        "type": "message_delta",
                        "delta": {
                            "stop_reason": anthropic::stop_reason_str(*stop_reason),
                            "stop_sequence": null,
                        },
                        "usage": anthropic::encode_usage(&u),
                    }),
                ));
                out.push(anthropic_frame(
                    "message_stop",
                    &json!({"type": "message_stop"}),
                ));
                self.stopped = true;
            }
            StreamEvent::Error { message, kind } => {
                let ty = anthropic_error_type(kind.as_deref());
                out.push(anthropic_frame(
                    "error",
                    &json!({"type": "error", "error": {"type": ty, "message": message}}),
                ));
                self.stopped = true;
            }
        }
    }

    // ------------------------------------------------------------- OpenAI

    fn openai_chunk(&self, delta: Value, finish_reason: Option<&str>) -> String {
        data_frame(&json!({
            "id": self.id,
            "object": "chat.completion.chunk",
            "created": self.created,
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": delta,
                "logprobs": null,
                "finish_reason": finish_reason,
            }],
        }))
    }

    fn openai_header(&mut self, out: &mut Vec<String>) {
        if self.header_sent {
            return;
        }
        self.header_sent = true;
        out.push(self.openai_chunk(json!({"role": "assistant", "content": ""}), None));
    }

    fn encode_openai(&mut self, ev: &StreamEvent, out: &mut Vec<String>) {
        match ev {
            StreamEvent::Start { .. } => self.openai_header(out),
            StreamEvent::TextDelta { text, .. } if !text.is_empty() => {
                self.openai_header(out);
                out.push(self.openai_chunk(json!({"content": text}), None));
            }
            StreamEvent::ThinkingDelta { text, .. } if !text.is_empty() => {
                self.openai_header(out);
                out.push(self.openai_chunk(json!({"reasoning_content": text}), None));
            }
            StreamEvent::ToolUseStart { index, id, name } => {
                self.openai_header(out);
                let ti = self.tool_idx.len();
                self.tool_idx.insert(*index, ti);
                out.push(self.openai_chunk(
                    json!({"tool_calls": [{
                        "index": ti,
                        "id": id,
                        "type": "function",
                        "function": {"name": name, "arguments": ""},
                    }]}),
                    None,
                ));
            }
            StreamEvent::ToolInputDelta {
                index,
                partial_json,
            } if !partial_json.is_empty() => {
                self.openai_header(out);
                let Some(&ti) = self.tool_idx.get(index) else {
                    return;
                };
                out.push(self.openai_chunk(
                    json!({"tool_calls": [{"index": ti, "function": {"arguments": partial_json}}]}),
                    None,
                ));
            }
            StreamEvent::Stop { stop_reason } => {
                self.openai_header(out);
                let mut reason = *stop_reason;
                if reason == StopReason::EndTurn && !self.tool_idx.is_empty() {
                    reason = StopReason::ToolUse;
                }
                out.push(self.openai_chunk(json!({}), Some(openai::finish_reason_str(reason))));
                if let Some(u) = &self.usage {
                    out.push(data_frame(&json!({
                        "id": self.id,
                        "object": "chat.completion.chunk",
                        "created": self.created,
                        "model": self.model,
                        "choices": [],
                        "usage": openai::encode_usage(u),
                    })));
                }
                self.stopped = true;
            }
            StreamEvent::Error { message, kind } => {
                let ty = anthropic_error_type(kind.as_deref());
                let code = match ty {
                    "rate_limit_error" => json!("rate_limit_exceeded"),
                    "overloaded_error" => json!("overloaded"),
                    _ => Value::Null,
                };
                out.push(data_frame(&json!({
                    "error": {"message": message, "type": ty, "code": code},
                })));
                self.stopped = true;
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------- Gemini

    fn gemini_chunk(&self, parts: Vec<Value>, finish: Option<&str>) -> String {
        let mut cand = json!({
            "content": {"role": "model", "parts": parts},
            "index": 0,
        });
        if let Some(f) = finish {
            cand["finishReason"] = json!(f);
        }
        let mut body = json!({
            "candidates": [cand],
            "modelVersion": self.model,
            "responseId": self.id,
        });
        if finish.is_some() {
            body["usageMetadata"] = gemini::encode_usage(&self.usage.unwrap_or_default());
        }
        data_frame(&body)
    }

    fn encode_gemini(&mut self, ev: &StreamEvent, out: &mut Vec<String>) {
        match ev {
            StreamEvent::TextDelta { text, .. } if !text.is_empty() => {
                out.push(self.gemini_chunk(vec![json!({"text": text})], None));
            }
            StreamEvent::ThinkingDelta { text, .. } if !text.is_empty() => {
                out.push(self.gemini_chunk(vec![json!({"text": text, "thought": true})], None));
            }
            StreamEvent::ToolUseStart { index, name, .. } => {
                self.gem_tools.insert(*index, (name.clone(), String::new()));
            }
            StreamEvent::ToolInputDelta {
                index,
                partial_json,
            } => {
                if let Some((_, args)) = self.gem_tools.get_mut(index) {
                    args.push_str(partial_json);
                }
            }
            StreamEvent::BlockStop { index } => {
                if let Some(part) = self.gemini_take_tool(*index) {
                    out.push(self.gemini_chunk(vec![part], None));
                }
            }
            StreamEvent::Stop { stop_reason } => {
                let mut pending: Vec<usize> = self.gem_tools.keys().copied().collect();
                pending.sort_unstable();
                let parts: Vec<Value> = pending
                    .into_iter()
                    .filter_map(|i| self.gemini_take_tool(i))
                    .collect();
                out.push(self.gemini_chunk(parts, Some(gemini::finish_reason_str(*stop_reason))));
                self.stopped = true;
            }
            StreamEvent::Error { message, kind } => {
                let (code, status) = match anthropic_error_type(kind.as_deref()) {
                    "rate_limit_error" => (429, "RESOURCE_EXHAUSTED"),
                    "overloaded_error" => (503, "UNAVAILABLE"),
                    "invalid_request_error" => (400, "INVALID_ARGUMENT"),
                    "authentication_error" => (401, "UNAUTHENTICATED"),
                    "permission_error" => (403, "PERMISSION_DENIED"),
                    "not_found_error" => (404, "NOT_FOUND"),
                    _ => (500, "INTERNAL"),
                };
                out.push(data_frame(&json!({
                    "error": {"code": code, "message": message, "status": status},
                })));
                self.stopped = true;
            }
            _ => {}
        }
    }

    fn gemini_take_tool(&mut self, index: usize) -> Option<Value> {
        let (name, args) = self.gem_tools.remove(&index)?;
        Some(json!({"functionCall": {"name": name, "args": ensure_object(&parse_args(&args))}}))
    }
}

/// Normalize an upstream error type (Anthropic, OpenAI or our own vocabulary)
/// to an Anthropic error type; unknown or missing → `api_error`.
pub(crate) fn anthropic_error_type(kind: Option<&str>) -> &'static str {
    let Some(k) = kind.map(str::trim).filter(|k| !k.is_empty()) else {
        return "api_error";
    };
    match k.to_ascii_lowercase().as_str() {
        "overloaded_error" | "overloaded" | "server_overloaded" | "unavailable" => {
            "overloaded_error"
        }
        "rate_limit_error"
        | "rate_limit_exceeded"
        | "rate_limit"
        | "requests"
        | "tokens"
        | "resource_exhausted" => "rate_limit_error",
        "invalid_request_error" | "invalid_request" => "invalid_request_error",
        "authentication_error" | "invalid_api_key" => "authentication_error",
        "permission_error" => "permission_error",
        "not_found_error" => "not_found_error",
        "request_too_large" => "request_too_large",
        _ => "api_error",
    }
}
