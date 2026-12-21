//! Upstream SSE events → IR stream events.

use std::collections::HashMap;

use hub_ir::{StopReason, StreamEvent, Usage, WireFormat};
use serde_json::Value;

use crate::util::{get_str, short_id, tool_call_id};
use crate::{anthropic, gemini, openai, Result, SseEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Thinking,
    Tool,
}

#[derive(Debug, Default)]
pub(crate) struct DecoderState {
    started: bool,
    stopped: bool,
    /// A terminal upstream event arrived (OpenAI `finish_reason`/`[DONE]`,
    /// Anthropic `message_delta.stop_reason`/`message_stop`, Gemini `finishReason`).
    terminal: bool,
    next_index: usize,
    /// Open IR blocks in start order.
    open: Vec<(usize, BlockKind)>,
    pending_stop: Option<StopReason>,
    saw_tool: bool,
    /// OpenAI `tool_calls[].index` → IR block index.
    openai_tools: HashMap<u64, usize>,
    openai_last_tool: Option<u64>,
    /// Anthropic upstream block index → IR index (None = skipped block).
    anthropic_blocks: HashMap<u64, Option<usize>>,
    /// Latest cumulative usage (Gemini reports it in every chunk). Only the
    /// final report is emitted: early chunks lack `cachedContentTokenCount`,
    /// and merging them by max would overstate uncached input tokens.
    usage: Option<Usage>,
}

/// Upstream error type (`overloaded_error`, `rate_limit_error`, ...), if any.
fn error_kind(err: &Value) -> Option<String> {
    if let Some(t) = get_str(err.get("type")).filter(|t| !t.is_empty()) {
        return Some(t.to_string());
    }
    // Gemini: {"code": 429, "status": "RESOURCE_EXHAUSTED"}
    let mapped = match get_str(err.get("status")) {
        Some("RESOURCE_EXHAUSTED") => "rate_limit_error",
        Some("UNAVAILABLE") => "overloaded_error",
        Some("INVALID_ARGUMENT") | Some("FAILED_PRECONDITION") => "invalid_request_error",
        Some("UNAUTHENTICATED") => "authentication_error",
        Some("PERMISSION_DENIED") => "permission_error",
        Some("NOT_FOUND") => "not_found_error",
        Some(_) => "api_error",
        None => return None,
    };
    Some(mapped.to_string())
}

fn error_event(err: &Value) -> StreamEvent {
    StreamEvent::Error {
        message: error_message(err),
        kind: error_kind(err),
    }
}

fn error_message(err: &Value) -> String {
    get_str(err.get("message"))
        .map(str::to_string)
        .or_else(|| err.as_str().map(str::to_string))
        .unwrap_or_else(|| err.to_string())
}

impl DecoderState {
    pub(crate) fn feed(&mut self, format: WireFormat, ev: &SseEvent) -> Result<Vec<StreamEvent>> {
        let data = ev.data.trim();
        if data.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        if data == "[DONE]" {
            self.terminal = true;
            self.flush_stop(&mut out);
            return Ok(out);
        }
        let v: Value = serde_json::from_str(data)?;
        match format {
            WireFormat::OpenaiChat => self.feed_openai(&v, &mut out),
            WireFormat::AnthropicMessages => self.feed_anthropic(ev, &v, &mut out),
            WireFormat::Gemini => self.feed_gemini(&v, &mut out),
            WireFormat::OpenaiResponses => {
                return Err(crate::TranslateError::Unsupported(
                    "openai-responses is not an upstream stream format".into(),
                ))
            }
        }
        Ok(out)
    }

    pub(crate) fn saw_terminal(&self) -> bool {
        self.terminal
    }

    pub(crate) fn finish(&mut self) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        if self.started && !self.stopped {
            if let Some(u) = self.usage.take() {
                out.push(StreamEvent::Usage { usage: u });
            }
        }
        self.flush_stop(&mut out);
        out
    }

    fn ensure_start(&mut self, id: Option<&str>, model: Option<&str>, out: &mut Vec<StreamEvent>) {
        if self.started {
            return;
        }
        self.started = true;
        out.push(StreamEvent::Start {
            id: id
                .map(str::to_string)
                .unwrap_or_else(|| format!("msg_{}", short_id())),
            model: model.unwrap_or_default().to_string(),
        });
    }

    fn close_all(&mut self, out: &mut Vec<StreamEvent>) {
        for (index, _) in self.open.drain(..) {
            out.push(StreamEvent::BlockStop { index });
        }
    }

    fn close_one(&mut self, index: usize, out: &mut Vec<StreamEvent>) {
        if let Some(pos) = self.open.iter().position(|(i, _)| *i == index) {
            self.open.remove(pos);
            out.push(StreamEvent::BlockStop { index });
        }
    }

    fn alloc(&mut self, kind: BlockKind) -> usize {
        let idx = self.next_index;
        self.next_index += 1;
        self.open.push((idx, kind));
        idx
    }

    /// Index of the current block of `kind`, opening a new one (and closing
    /// any other open block) when needed.
    fn ensure_block(&mut self, kind: BlockKind, out: &mut Vec<StreamEvent>) -> usize {
        if let Some(&(idx, k)) = self.open.last() {
            if k == kind {
                return idx;
            }
        }
        self.close_all(out);
        let index = self.alloc(kind);
        out.push(match kind {
            BlockKind::Thinking => StreamEvent::ThinkingStart { index },
            _ => StreamEvent::TextStart { index },
        });
        index
    }

    fn flush_stop(&mut self, out: &mut Vec<StreamEvent>) {
        if !self.started || self.stopped {
            return;
        }
        self.close_all(out);
        let mut reason = self.pending_stop.take().unwrap_or(StopReason::EndTurn);
        if reason == StopReason::EndTurn && self.saw_tool {
            reason = StopReason::ToolUse;
        }
        out.push(StreamEvent::Stop {
            stop_reason: reason,
        });
        self.stopped = true;
    }

    // ------------------------------------------------------------- OpenAI

    fn feed_openai(&mut self, v: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            out.push(error_event(err));
            return;
        }
        self.ensure_start(get_str(v.get("id")), get_str(v.get("model")), out);
        if let Some(choice) = v.pointer("/choices/0") {
            let delta = choice.get("delta").unwrap_or(&Value::Null);
            for key in ["reasoning_content", "reasoning"] {
                if let Some(t) = get_str(delta.get(key)).filter(|t| !t.is_empty()) {
                    let index = self.ensure_block(BlockKind::Thinking, out);
                    out.push(StreamEvent::ThinkingDelta {
                        index,
                        text: t.to_string(),
                    });
                    break;
                }
            }
            if let Some(t) = get_str(delta.get("content")).filter(|t| !t.is_empty()) {
                let index = self.ensure_block(BlockKind::Text, out);
                out.push(StreamEvent::TextDelta {
                    index,
                    text: t.to_string(),
                });
            }
            if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for tc in calls {
                    self.openai_tool_delta(tc, out);
                }
            }
            if let Some(fr) = get_str(choice.get("finish_reason")) {
                self.terminal = true;
                self.close_all(out);
                self.pending_stop = Some(openai::map_finish_reason(fr));
            }
        }
        let mut had_usage = false;
        if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
            out.push(StreamEvent::Usage {
                usage: openai::decode_usage(u),
            });
            had_usage = true;
        }
        if had_usage && self.pending_stop.is_some() {
            self.flush_stop(out);
        }
    }

    fn openai_tool_delta(&mut self, tc: &Value, out: &mut Vec<StreamEvent>) {
        let id = get_str(tc.get("id")).filter(|s| !s.is_empty());
        let oi = match tc.get("index").and_then(Value::as_u64) {
            Some(i) => i,
            // No index: a new call when it carries an id, else continue the last.
            None => match (id, self.openai_last_tool) {
                (None, Some(last)) => last,
                _ => self.openai_tools.len() as u64,
            },
        };
        self.openai_last_tool = Some(oi);
        let index = match self.openai_tools.get(&oi) {
            Some(&i) => i,
            None => {
                self.close_all(out);
                let index = self.alloc(BlockKind::Tool);
                self.openai_tools.insert(oi, index);
                self.saw_tool = true;
                out.push(StreamEvent::ToolUseStart {
                    index,
                    id: id.map(str::to_string).unwrap_or_else(tool_call_id),
                    name: get_str(tc.pointer("/function/name"))
                        .unwrap_or_default()
                        .to_string(),
                });
                index
            }
        };
        let args = match tc.pointer("/function/arguments") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        if !args.is_empty() {
            out.push(StreamEvent::ToolInputDelta {
                index,
                partial_json: args,
            });
        }
    }

    // ---------------------------------------------------------- Anthropic

    fn feed_anthropic(&mut self, ev: &SseEvent, v: &Value, out: &mut Vec<StreamEvent>) {
        let ty = get_str(v.get("type")).or(ev.event.as_deref()).unwrap_or("");
        match ty {
            "message_start" => {
                let msg = v.get("message").unwrap_or(&Value::Null);
                self.ensure_start(get_str(msg.get("id")), get_str(msg.get("model")), out);
                if let Some(u) = msg.get("usage").filter(|u| u.is_object()) {
                    out.push(StreamEvent::Usage {
                        usage: anthropic::decode_usage(u),
                    });
                }
            }
            "content_block_start" => {
                self.ensure_start(None, None, out);
                let up = v.get("index").and_then(Value::as_u64).unwrap_or(0);
                let cb = v.get("content_block").unwrap_or(&Value::Null);
                let mapped = match get_str(cb.get("type")) {
                    Some("text") => {
                        let index = self.alloc(BlockKind::Text);
                        out.push(StreamEvent::TextStart { index });
                        if let Some(t) = get_str(cb.get("text")).filter(|t| !t.is_empty()) {
                            out.push(StreamEvent::TextDelta {
                                index,
                                text: t.to_string(),
                            });
                        }
                        Some(index)
                    }
                    Some("thinking") => {
                        let index = self.alloc(BlockKind::Thinking);
                        out.push(StreamEvent::ThinkingStart { index });
                        if let Some(t) = get_str(cb.get("thinking")).filter(|t| !t.is_empty()) {
                            out.push(StreamEvent::ThinkingDelta {
                                index,
                                text: t.to_string(),
                            });
                        }
                        Some(index)
                    }
                    Some("redacted_thinking") => {
                        let index = self.alloc(BlockKind::Thinking);
                        out.push(StreamEvent::RedactedThinking {
                            index,
                            data: get_str(cb.get("data")).unwrap_or_default().to_string(),
                        });
                        Some(index)
                    }
                    Some("tool_use") => {
                        let index = self.alloc(BlockKind::Tool);
                        self.saw_tool = true;
                        out.push(StreamEvent::ToolUseStart {
                            index,
                            id: get_str(cb.get("id"))
                                .map(str::to_string)
                                .unwrap_or_else(tool_call_id),
                            name: get_str(cb.get("name")).unwrap_or_default().to_string(),
                        });
                        if let Some(input) = cb
                            .get("input")
                            .filter(|i| i.as_object().is_some_and(|o| !o.is_empty()))
                        {
                            out.push(StreamEvent::ToolInputDelta {
                                index,
                                partial_json: input.to_string(),
                            });
                        }
                        Some(index)
                    }
                    _ => None,
                };
                self.anthropic_blocks.insert(up, mapped);
            }
            "content_block_delta" => {
                let up = v.get("index").and_then(Value::as_u64).unwrap_or(0);
                let Some(Some(index)) = self.anthropic_blocks.get(&up).copied() else {
                    return;
                };
                let d = v.get("delta").unwrap_or(&Value::Null);
                match get_str(d.get("type")) {
                    Some("text_delta") => out.push(StreamEvent::TextDelta {
                        index,
                        text: get_str(d.get("text")).unwrap_or_default().to_string(),
                    }),
                    Some("thinking_delta") => out.push(StreamEvent::ThinkingDelta {
                        index,
                        text: get_str(d.get("thinking")).unwrap_or_default().to_string(),
                    }),
                    Some("signature_delta") => out.push(StreamEvent::ThinkingSignature {
                        index,
                        signature: get_str(d.get("signature")).unwrap_or_default().to_string(),
                    }),
                    Some("input_json_delta") => {
                        let pj = get_str(d.get("partial_json")).unwrap_or_default();
                        if !pj.is_empty() {
                            out.push(StreamEvent::ToolInputDelta {
                                index,
                                partial_json: pj.to_string(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let up = v.get("index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(Some(index)) = self.anthropic_blocks.remove(&up) {
                    self.close_one(index, out);
                }
            }
            "message_delta" => {
                self.ensure_start(None, None, out);
                if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                    out.push(StreamEvent::Usage {
                        usage: anthropic::decode_usage(u),
                    });
                }
                if let Some(r) = get_str(v.pointer("/delta/stop_reason")) {
                    // The answer is complete once the stop reason arrived; a cut
                    // before `message_stop` loses nothing.
                    self.terminal = true;
                    self.pending_stop = Some(anthropic::map_stop_reason(r));
                    self.flush_stop(out);
                }
            }
            "message_stop" => {
                self.terminal = true;
                self.flush_stop(out);
            }
            "error" => out.push(match v.get("error") {
                Some(err) => error_event(err),
                None => StreamEvent::error(v.to_string()),
            }),
            _ => {}
        }
    }

    // ------------------------------------------------------------- Gemini

    fn feed_gemini(&mut self, v: &Value, out: &mut Vec<StreamEvent>) {
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            out.push(error_event(err));
            return;
        }
        self.ensure_start(
            get_str(v.get("responseId")),
            get_str(v.get("modelVersion")),
            out,
        );
        if let Some(u) = v.get("usageMetadata").filter(|u| u.is_object()) {
            let u = gemini::decode_usage(u);
            if self.stopped {
                out.push(StreamEvent::Usage { usage: u });
            } else {
                self.usage = Some(u);
            }
        }
        let cand = v.pointer("/candidates/0");
        if let Some(parts) = cand
            .and_then(|c| c.pointer("/content/parts"))
            .and_then(Value::as_array)
        {
            for p in parts {
                if let Some(fc) = p.get("functionCall") {
                    self.close_all(out);
                    let index = self.alloc(BlockKind::Tool);
                    self.saw_tool = true;
                    out.push(StreamEvent::ToolUseStart {
                        index,
                        id: get_str(fc.get("id"))
                            .map(str::to_string)
                            .unwrap_or_else(tool_call_id),
                        name: get_str(fc.get("name")).unwrap_or_default().to_string(),
                    });
                    let args = fc
                        .get("args")
                        .filter(|a| !a.is_null())
                        .map(Value::to_string)
                        .unwrap_or_else(|| "{}".into());
                    out.push(StreamEvent::ToolInputDelta {
                        index,
                        partial_json: args,
                    });
                    self.close_one(index, out);
                } else if let Some(t) = get_str(p.get("text")).filter(|t| !t.is_empty()) {
                    if p.get("thought").and_then(Value::as_bool) == Some(true) {
                        let index = self.ensure_block(BlockKind::Thinking, out);
                        out.push(StreamEvent::ThinkingDelta {
                            index,
                            text: t.to_string(),
                        });
                    } else {
                        let index = self.ensure_block(BlockKind::Text, out);
                        out.push(StreamEvent::TextDelta {
                            index,
                            text: t.to_string(),
                        });
                    }
                }
            }
        }
        let finish = cand.and_then(|c| get_str(c.get("finishReason")));
        let blocked = cand.is_none() && v.pointer("/promptFeedback/blockReason").is_some();
        if finish.is_some() || blocked {
            self.terminal = true;
            self.close_all(out);
            self.pending_stop = Some(match finish {
                Some(r) => gemini::map_finish_reason(r),
                None => StopReason::ContentFilter,
            });
            if let Some(u) = self.usage.take() {
                out.push(StreamEvent::Usage { usage: u });
            }
            self.flush_stop(out);
        }
    }
}

impl crate::StreamDecoder {
    /// Whether the upstream sent a terminal event (OpenAI `finish_reason` or
    /// `[DONE]`, Anthropic `message_delta.stop_reason` or `message_stop`, Gemini
    /// `finishReason`). When the upstream stream hits EOF and this is false, the
    /// answer was truncated: callers must report an error instead of calling
    /// [`crate::StreamDecoder::finish`], which would synthesize a clean stop.
    pub fn saw_terminal(&self) -> bool {
        self.state.saw_terminal()
    }
}
