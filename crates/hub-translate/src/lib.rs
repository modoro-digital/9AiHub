//! Wire-format translation between client/provider dialects and the canonical IR.
//!
//! CONTRACT (fixed public API; implementations may add items but not change these):
//! - request:  [`decode_request`], [`encode_request`]
//! - response: [`decode_response`], [`encode_response`]
//! - stream:   [`SseParser`], [`StreamDecoder`], [`StreamEncoder`]
//! - errors:   [`encode_error`]
#![forbid(unsafe_code)]

use hub_ir::{ChatRequest, ChatResponse, StreamEvent, WireFormat};
use serde_json::Value;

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
    let _ = (format, body);
    todo!("hub-translate: decode_request")
}

/// Encode an IR request into the body for an upstream provider speaking `format`.
/// `upstream_model` replaces `req.model` (which may be `hub/...`).
pub fn encode_request(format: WireFormat, req: &ChatRequest, upstream_model: &str) -> Result<Value> {
    let _ = (format, req, upstream_model);
    todo!("hub-translate: encode_request")
}

/// Decode a non-streaming upstream response body.
pub fn decode_response(format: WireFormat, body: &Value) -> Result<ChatResponse> {
    let _ = (format, body);
    todo!("hub-translate: decode_response")
}

/// Encode an IR response for a client speaking `format`.
pub fn encode_response(format: WireFormat, resp: &ChatResponse) -> Value {
    let _ = (format, resp);
    todo!("hub-translate: encode_response")
}

/// Error body in the client's dialect (e.g. Anthropic `{"type":"error","error":{...}}`).
pub fn encode_error(format: WireFormat, status: u16, message: &str) -> Value {
    let _ = (format, status, message);
    todo!("hub-translate: encode_error")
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
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        let _ = (&mut self.buf, chunk);
        todo!("hub-translate: SseParser::push")
    }
}

/// Converts upstream SSE events (in the provider's format) to IR stream events.
pub struct StreamDecoder {
    format: WireFormat,
}

impl StreamDecoder {
    pub fn new(format: WireFormat) -> Self {
        Self { format }
    }
    pub fn format(&self) -> WireFormat {
        self.format
    }
    /// Returns zero or more IR events for one upstream SSE event.
    pub fn feed(&mut self, ev: &SseEvent) -> Result<Vec<StreamEvent>> {
        let _ = ev;
        todo!("hub-translate: StreamDecoder::feed")
    }
    /// Called at end of upstream stream; flushes pending events (e.g. missing Stop).
    pub fn finish(&mut self) -> Vec<StreamEvent> {
        todo!("hub-translate: StreamDecoder::finish")
    }
}

/// Converts IR stream events into SSE frames (complete `event:`/`data:` text
/// blocks ending in a blank line) for a client speaking `format`.
pub struct StreamEncoder {
    format: WireFormat,
}

impl StreamEncoder {
    pub fn new(format: WireFormat) -> Self {
        Self { format }
    }
    pub fn format(&self) -> WireFormat {
        self.format
    }
    pub fn encode(&mut self, ev: &StreamEvent) -> Vec<String> {
        let _ = ev;
        todo!("hub-translate: StreamEncoder::encode")
    }
    /// Trailer frames at end of stream (e.g. OpenAI `data: [DONE]`).
    pub fn finish(&mut self) -> Vec<String> {
        todo!("hub-translate: StreamEncoder::finish")
    }
}
