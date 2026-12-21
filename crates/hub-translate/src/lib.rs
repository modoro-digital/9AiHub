//! Wire-format translation between client/provider dialects and the canonical IR.
//!
//! CONTRACT (fixed public API; implementations may add items but not change these):
//! - request:  [`decode_request`], [`encode_request`]
//! - response: [`decode_response`], [`encode_response`]
//! - stream:   [`SseParser`], [`StreamDecoder`], [`StreamEncoder`]
//! - errors:   [`encode_error`]
#![forbid(unsafe_code)]

use hub_ir::{ChatRequest, ChatResponse, StreamEvent, WireFormat};
use serde_json::{json, Value};

mod anthropic;
mod gemini;
mod openai;
mod sse;
mod stream_decode;
mod stream_encode;
mod util;

pub use anthropic::DEFAULT_MAX_TOKENS;
pub use gemini::clean_schema as clean_gemini_schema;

/// Key in [`ChatRequest::extra`] recording the wire format the request was
/// decoded from. Unknown fields in `extra` are passed back to the upstream
/// only when it speaks this same format.
pub const SOURCE_FORMAT_KEY: &str = "_hub_source_format";

#[derive(Debug, thiserror::Error)]
pub enum TranslateError {
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, TranslateError>;

/// Decode a client request body in `format` into the IR.
pub fn decode_request(format: WireFormat, body: &Value) -> Result<ChatRequest> {
    if !body.is_object() {
        return Err(TranslateError::Invalid(
            "request body must be a JSON object".into(),
        ));
    }
    let mut req = match format {
        WireFormat::OpenaiChat => openai::decode_request(body)?,
        WireFormat::AnthropicMessages => anthropic::decode_request(body)?,
        WireFormat::Gemini => {
            return Err(TranslateError::Unsupported(
                "gemini is not supported as a client request format".into(),
            ))
        }
    };
    // Always recorded so encoders know when client and upstream formats match.
    req.extra.insert(
        SOURCE_FORMAT_KEY.into(),
        Value::String(format.as_str().into()),
    );
    Ok(req)
}

/// Encode an IR request into the body for an upstream provider speaking `format`.
/// `upstream_model` replaces `req.model` (which may be `hub/...`).
pub fn encode_request(
    format: WireFormat,
    req: &ChatRequest,
    upstream_model: &str,
) -> Result<Value> {
    match format {
        WireFormat::OpenaiChat => openai::encode_request(req, upstream_model),
        WireFormat::AnthropicMessages => anthropic::encode_request(req, upstream_model),
        WireFormat::Gemini => gemini::encode_request(req, upstream_model),
    }
}

/// Decode a non-streaming upstream response body.
pub fn decode_response(format: WireFormat, body: &Value) -> Result<ChatResponse> {
    if let Some(err) = body.get("error").filter(|e| !e.is_null()) {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| err.to_string());
        return Err(TranslateError::Invalid(format!("upstream error: {msg}")));
    }
    if !body.is_object() {
        return Err(TranslateError::Invalid(
            "response body must be a JSON object".into(),
        ));
    }
    match format {
        WireFormat::OpenaiChat => openai::decode_response(body),
        WireFormat::AnthropicMessages => anthropic::decode_response(body),
        WireFormat::Gemini => gemini::decode_response(body),
    }
}

/// Encode an IR response for a client speaking `format`.
pub fn encode_response(format: WireFormat, resp: &ChatResponse) -> Value {
    match format {
        WireFormat::OpenaiChat => openai::encode_response(resp),
        WireFormat::AnthropicMessages => anthropic::encode_response(resp),
        WireFormat::Gemini => gemini::encode_response(resp),
    }
}

/// Error body in the client's dialect (e.g. Anthropic `{"type":"error","error":{...}}`).
pub fn encode_error(format: WireFormat, status: u16, message: &str) -> Value {
    match format {
        WireFormat::OpenaiChat => {
            let (ty, code) = match status {
                400 | 404 | 409 | 413 | 422 => ("invalid_request_error", Value::Null),
                401 => ("authentication_error", json!("invalid_api_key")),
                403 => ("permission_error", Value::Null),
                429 => ("rate_limit_error", json!("rate_limit_exceeded")),
                503 | 529 => ("overloaded_error", json!("overloaded")),
                _ => ("api_error", Value::Null),
            };
            let code = if code.is_null() {
                json!(status.to_string())
            } else {
                code
            };
            json!({"error": {"message": message, "type": ty, "param": null, "code": code}})
        }
        WireFormat::AnthropicMessages => {
            let ty = match status {
                400 | 409 | 413 | 422 => "invalid_request_error",
                401 => "authentication_error",
                403 => "permission_error",
                404 => "not_found_error",
                429 => "rate_limit_error",
                503 | 529 => "overloaded_error",
                _ => "api_error",
            };
            json!({"type": "error", "error": {"type": ty, "message": message}})
        }
        WireFormat::Gemini => {
            let st = match status {
                400 | 413 | 422 => "INVALID_ARGUMENT",
                401 => "UNAUTHENTICATED",
                403 => "PERMISSION_DENIED",
                404 => "NOT_FOUND",
                409 => "ABORTED",
                429 => "RESOURCE_EXHAUSTED",
                503 | 529 => "UNAVAILABLE",
                504 => "DEADLINE_EXCEEDED",
                _ => "INTERNAL",
            };
            json!({"error": {"code": status, "message": message, "status": st}})
        }
    }
}

/// One parsed Server-Sent Event.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// Incremental SSE parser: feed arbitrary byte chunks, get complete events.
#[derive(Debug, Default)]
pub struct SseParser {
    buf: Vec<u8>,
    event: Option<String>,
    data: Vec<String>,
    has_data: bool,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(line) = sse::take_line(&mut self.buf) {
            self.handle_line(&line, &mut out);
        }
        out
    }

    /// Flush at end of input: processes a trailing unterminated line and
    /// dispatches a pending event that was not followed by a blank line.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let mut rest = std::mem::take(&mut self.buf);
            if rest.last() == Some(&b'\r') {
                rest.pop();
            }
            let line = String::from_utf8_lossy(&rest).into_owned();
            self.handle_line(&line, &mut out);
        }
        self.handle_line("", &mut out);
        out
    }

    fn handle_line(&mut self, line: &str, out: &mut Vec<SseEvent>) {
        if line.is_empty() {
            if self.has_data {
                out.push(SseEvent {
                    event: self.event.take(),
                    data: std::mem::take(&mut self.data).join("\n"),
                });
            }
            self.event = None;
            self.data.clear();
            self.has_data = false;
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => {
                self.data.push(value.to_string());
                self.has_data = true;
            }
            _ => {}
        }
    }
}

/// Converts upstream SSE events (in the provider's format) to IR stream events.
pub struct StreamDecoder {
    format: WireFormat,
    state: stream_decode::DecoderState,
}

impl StreamDecoder {
    pub fn new(format: WireFormat) -> Self {
        Self {
            format,
            state: stream_decode::DecoderState::default(),
        }
    }
    pub fn format(&self) -> WireFormat {
        self.format
    }
    /// Returns zero or more IR events for one upstream SSE event.
    pub fn feed(&mut self, ev: &SseEvent) -> Result<Vec<StreamEvent>> {
        self.state.feed(self.format, ev)
    }
    /// Called at end of upstream stream; flushes pending events (e.g. missing Stop).
    pub fn finish(&mut self) -> Vec<StreamEvent> {
        self.state.finish()
    }
}

/// Converts IR stream events into SSE frames (complete `event:`/`data:` text
/// blocks ending in a blank line) for a client speaking `format`.
pub struct StreamEncoder {
    format: WireFormat,
    state: stream_encode::EncoderState,
}

impl StreamEncoder {
    pub fn new(format: WireFormat) -> Self {
        Self {
            format,
            state: stream_encode::EncoderState::default(),
        }
    }
    pub fn format(&self) -> WireFormat {
        self.format
    }
    pub fn encode(&mut self, ev: &StreamEvent) -> Vec<String> {
        self.state.encode(self.format, ev)
    }
    /// Trailer frames at end of stream (e.g. OpenAI `data: [DONE]`).
    pub fn finish(&mut self) -> Vec<String> {
        self.state.finish(self.format)
    }
}
