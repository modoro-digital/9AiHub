//! Canonical intermediate representation (IR) shared by every 9AIHub crate.
//!
//! Every client request is decoded into [`ChatRequest`], routed, and encoded
//! into the upstream provider's wire format. Responses and stream events flow
//! back through [`ChatResponse`] and [`StreamEvent`].
//!
//! The IR follows the Anthropic Messages shape because it is the richest of
//! the supported formats: tool results live inside `user` messages as
//! [`ContentPart::ToolResult`], and the system prompt is separate.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// API dialect spoken by a client or a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireFormat {
    /// OpenAI `POST /v1/chat/completions` (also used by OpenRouter, Ollama, DeepSeek, ...).
    OpenaiChat,
    /// Anthropic `POST /v1/messages`.
    AnthropicMessages,
    /// Google Gemini `generateContent` / `streamGenerateContent`.
    Gemini,
    /// OpenAI `POST /v1/responses` (Responses API; used by Codex CLI).
    /// Client-side only: no upstream provider is called in this format.
    OpenaiResponses,
}

impl WireFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            WireFormat::OpenaiChat => "openai-chat",
            WireFormat::AnthropicMessages => "anthropic-messages",
            WireFormat::Gemini => "gemini",
            WireFormat::OpenaiResponses => "openai-responses",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ImageSource {
    Base64 { media_type: String, data: String },
    Url { url: String },
}

/// One block of message content.
///
/// `cache_control` carries an Anthropic prompt-caching breakpoint (e.g.
/// `{"type":"ephemeral"}` or `{"type":"ephemeral","ttl":"1h"}`) verbatim. It is
/// forwarded only to Anthropic upstreams; other encoders drop it (OpenAI and
/// Gemini cache automatically). The value is opaque to 9AIHub so new options
/// pass through untouched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cache_control: Option<Value>,
    },
    Image {
        source: ImageSource,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cache_control: Option<Value>,
    },
    /// A tool call made by the assistant.
    ToolUse {
        id: String,
        name: String,
        input: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cache_control: Option<Value>,
    },
    /// The result of a tool call, sent back by the client in a `user` message.
    ToolResult {
        tool_use_id: String,
        /// Text and image parts only.
        content: Vec<ContentPart>,
        #[serde(default)]
        is_error: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cache_control: Option<Value>,
    },
    /// Model reasoning. `signature` must be echoed back to Anthropic unchanged.
    Thinking {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    /// Anthropic `redacted_thinking`: encrypted reasoning that must be echoed
    /// back unchanged. Only meaningful to Anthropic; other encoders drop it.
    RedactedThinking { data: String },
}

impl ContentPart {
    pub fn text(s: impl Into<String>) -> Self {
        ContentPart::Text {
            text: s.into(),
            cache_control: None,
        }
    }

    pub fn image(source: ImageSource) -> Self {
        ContentPart::Image {
            source,
            cache_control: None,
        }
    }

    pub fn tool_use(id: impl Into<String>, name: impl Into<String>, input: Value) -> Self {
        ContentPart::ToolUse {
            id: id.into(),
            name: name.into(),
            input,
            cache_control: None,
        }
    }

    pub fn tool_result(
        tool_use_id: impl Into<String>,
        content: Vec<ContentPart>,
        is_error: bool,
    ) -> Self {
        ContentPart::ToolResult {
            tool_use_id: tool_use_id.into(),
            content,
            is_error,
            cache_control: None,
        }
    }

    /// The part's prompt-caching breakpoint, if any.
    pub fn cache_control(&self) -> Option<&Value> {
        match self {
            ContentPart::Text { cache_control, .. }
            | ContentPart::Image { cache_control, .. }
            | ContentPart::ToolUse { cache_control, .. }
            | ContentPart::ToolResult { cache_control, .. } => cache_control.as_ref(),
            ContentPart::Thinking { .. } | ContentPart::RedactedThinking { .. } => None,
        }
    }

    /// Set (or clear) the caching breakpoint. No-op for thinking parts, which
    /// cannot carry one.
    pub fn set_cache_control(&mut self, cc: Option<Value>) {
        match self {
            ContentPart::Text { cache_control, .. }
            | ContentPart::Image { cache_control, .. }
            | ContentPart::ToolUse { cache_control, .. }
            | ContentPart::ToolResult { cache_control, .. } => *cache_control = cc,
            ContentPart::Thinking { .. } | ContentPart::RedactedThinking { .. } => {}
        }
    }

    /// Builder form of [`ContentPart::set_cache_control`].
    pub fn with_cache_control(mut self, cc: Option<Value>) -> Self {
        self.set_cache_control(cc);
        self
    }

    /// Concatenated text of this part (recurses into tool results).
    pub fn plain_text(&self) -> String {
        match self {
            ContentPart::Text { text, .. } => text.clone(),
            ContentPart::Thinking { text, .. } => text.clone(),
            ContentPart::ToolResult { content, .. } => content
                .iter()
                .map(|p| p.plain_text())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<ContentPart>,
}

impl Message {
    pub fn user_text(s: impl Into<String>) -> Self {
        Message {
            role: Role::User,
            content: vec![ContentPart::text(s)],
        }
    }
    pub fn assistant_text(s: impl Into<String>) -> Self {
        Message {
            role: Role::Assistant,
            content: vec![ContentPart::text(s)],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// JSON Schema for the tool input.
    pub input_schema: Value,
    /// Anthropic prompt-caching breakpoint (see [`ContentPart`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<Value>,
}

impl Tool {
    pub fn new(name: impl Into<String>, description: Option<String>, input_schema: Value) -> Self {
        Tool {
            name: name.into(),
            description,
            input_schema,
            cache_control: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolChoice {
    Auto,
    Any,
    None,
    Tool { name: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThinkingConfig {
    /// Token budget for extended thinking (Anthropic) / reasoning effort mapping (OpenAI).
    pub budget_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ChatRequest {
    /// Model as requested by the client (e.g. `hub/balanced`, `anthropic/claude-sonnet-4-5`).
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub system: Vec<ContentPart>,
    pub messages: Vec<Message>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<Tool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stop: Vec<String>,
    #[serde(default)]
    pub stream: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingConfig>,
    /// Wire format the request was decoded from (set by the translator).
    /// Encoders use it to decide when client and upstream formats match, e.g.
    /// to pass [`ChatRequest::extra`] through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_format: Option<WireFormat>,
    /// Format-specific fields we do not model. Passed through only when the
    /// client and provider share the same wire format.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

impl ChatRequest {
    pub fn has_images(&self) -> bool {
        self.messages.iter().any(|m| {
            m.content.iter().any(|p| match p {
                ContentPart::Image { .. } => true,
                ContentPart::ToolResult { content, .. } => content
                    .iter()
                    .any(|c| matches!(c, ContentPart::Image { .. })),
                _ => false,
            })
        })
    }

    /// Position of the last part carrying a prompt-caching breakpoint.
    ///
    /// Anthropic caches the prefix in the order `tools` → `system` →
    /// `messages`, so a breakpoint in a message always comes after one in
    /// the system prompt or tools.
    pub fn last_cache_breakpoint(&self) -> Option<CacheBreakpoint> {
        for (mi, m) in self.messages.iter().enumerate().rev() {
            if let Some(pi) = m.content.iter().rposition(|p| p.cache_control().is_some()) {
                return Some(CacheBreakpoint::Message {
                    message: mi,
                    part: pi,
                });
            }
        }
        if self.system.iter().any(|p| p.cache_control().is_some()) {
            return Some(CacheBreakpoint::System);
        }
        if self.tools.iter().any(|t| t.cache_control.is_some()) {
            return Some(CacheBreakpoint::Tools);
        }
        None
    }

    /// Rough input size estimate (chars / 4) used for context-window checks.
    pub fn approx_input_tokens(&self) -> u64 {
        let mut chars: usize = self.system.iter().map(|p| p.plain_text().len()).sum();
        for m in &self.messages {
            for p in &m.content {
                chars += match p {
                    ContentPart::ToolUse { input, .. } => input.to_string().len(),
                    other => other.plain_text().len(),
                };
            }
        }
        for t in &self.tools {
            chars += t.input_schema.to_string().len() + t.name.len();
        }
        (chars as u64) / 4
    }
}

/// Where the last prompt-caching breakpoint of a request sits.
/// See [`ChatRequest::last_cache_breakpoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheBreakpoint {
    Tools,
    System,
    Message { message: usize, part: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    StopSequence,
    ToolUse,
    ContentFilter,
    Error,
}

/// Token usage, normalized to Anthropic semantics.
///
/// `input_tokens` counts only uncached input: it EXCLUDES tokens read from the
/// prompt cache (`cache_read_tokens`) and tokens written to it
/// (`cache_write_tokens`). Total prompt size is the sum of the three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Usage {
    /// Uncached input tokens (excludes cache reads and writes).
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
}

impl Usage {
    /// Merge a later usage report into this one, keeping the max of each field
    /// (providers report cumulative values in streams).
    pub fn merge_max(&mut self, other: &Usage) {
        self.input_tokens = self.input_tokens.max(other.input_tokens);
        self.output_tokens = self.output_tokens.max(other.output_tokens);
        self.cache_read_tokens = self.cache_read_tokens.max(other.cache_read_tokens);
        self.cache_write_tokens = self.cache_write_tokens.max(other.cache_write_tokens);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatResponse {
    pub id: String,
    pub model: String,
    pub content: Vec<ContentPart>,
    pub stop_reason: StopReason,
    pub usage: Usage,
}

/// Provider-neutral streaming events. Block indexes are contiguous from 0 in
/// the order blocks are started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Start {
        id: String,
        model: String,
    },
    TextStart {
        index: usize,
    },
    TextDelta {
        index: usize,
        text: String,
    },
    ThinkingStart {
        index: usize,
    },
    ThinkingDelta {
        index: usize,
        text: String,
    },
    ThinkingSignature {
        index: usize,
        signature: String,
    },
    /// A complete Anthropic `redacted_thinking` block (opaque `data`), closed
    /// by a following [`StreamEvent::BlockStop`]. Non-Anthropic clients ignore it.
    RedactedThinking {
        index: usize,
        data: String,
    },
    ToolUseStart {
        index: usize,
        id: String,
        name: String,
    },
    ToolInputDelta {
        index: usize,
        partial_json: String,
    },
    BlockStop {
        index: usize,
    },
    Usage {
        usage: Usage,
    },
    Stop {
        stop_reason: StopReason,
    },
    Error {
        message: String,
        /// Upstream error type when known, in Anthropic/OpenAI vocabulary
        /// (`overloaded_error`, `rate_limit_error`, `api_error`, ...).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
    },
}

impl StreamEvent {
    /// An [`StreamEvent::Error`] without a known upstream type.
    pub fn error(message: impl Into<String>) -> Self {
        StreamEvent::Error {
            message: message.into(),
            kind: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_error_kind_is_optional() {
        let e: StreamEvent = serde_json::from_str(r#"{"type":"error","message":"x"}"#).unwrap();
        assert_eq!(e, StreamEvent::error("x"));
        let k = StreamEvent::Error {
            message: "busy".into(),
            kind: Some("overloaded_error".into()),
        };
        let v = serde_json::to_value(&k).unwrap();
        assert_eq!(v["kind"], "overloaded_error");
        assert_eq!(serde_json::from_value::<StreamEvent>(v).unwrap(), k);
    }

    #[test]
    fn content_part_roundtrip() {
        let p = ContentPart::tool_result("t1", vec![ContentPart::text("ok")], false);
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["type"], "tool_result");
        let back: ContentPart = serde_json::from_value(v).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn cache_control_serde_is_additive() {
        let p = ContentPart::text("hi");
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            serde_json::json!({"type": "text", "text": "hi"})
        );
        let cc = serde_json::json!({"type": "ephemeral", "ttl": "1h"});
        let p = p.with_cache_control(Some(cc.clone()));
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["cache_control"], cc);
        assert_eq!(serde_json::from_value::<ContentPart>(v).unwrap(), p);
        let r = ContentPart::RedactedThinking { data: "x".into() };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"type": "redacted_thinking", "data": "x"})
        );
        assert_eq!(r.clone().with_cache_control(Some(cc)), r);
    }

    #[test]
    fn last_cache_breakpoint_order() {
        let cc = Some(serde_json::json!({"type": "ephemeral"}));
        let mut r = ChatRequest {
            model: "m".into(),
            messages: vec![Message::user_text("a"), Message::assistant_text("b")],
            ..Default::default()
        };
        assert_eq!(r.last_cache_breakpoint(), None);
        r.tools.push(Tool {
            cache_control: cc.clone(),
            ..Tool::new("f", None, serde_json::json!({}))
        });
        assert_eq!(r.last_cache_breakpoint(), Some(CacheBreakpoint::Tools));
        r.system
            .push(ContentPart::text("s").with_cache_control(cc.clone()));
        assert_eq!(r.last_cache_breakpoint(), Some(CacheBreakpoint::System));
        r.messages[0].content[0].set_cache_control(cc.clone());
        assert_eq!(
            r.last_cache_breakpoint(),
            Some(CacheBreakpoint::Message {
                message: 0,
                part: 0
            })
        );
        r.messages[1]
            .content
            .push(ContentPart::text("c").with_cache_control(cc));
        assert_eq!(
            r.last_cache_breakpoint(),
            Some(CacheBreakpoint::Message {
                message: 1,
                part: 1
            })
        );
    }

    #[test]
    fn approx_tokens_counts_text() {
        let r = ChatRequest {
            model: "m".into(),
            messages: vec![Message::user_text("a".repeat(400))],
            ..Default::default()
        };
        assert_eq!(r.approx_input_tokens(), 100);
    }
}
