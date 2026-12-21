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
}

impl WireFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            WireFormat::OpenaiChat => "openai-chat",
            WireFormat::AnthropicMessages => "anthropic-messages",
            WireFormat::Gemini => "gemini",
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text {
        text: String,
    },
    Image {
        source: ImageSource,
    },
    /// A tool call made by the assistant.
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    /// The result of a tool call, sent back by the client in a `user` message.
    ToolResult {
        tool_use_id: String,
        /// Text and image parts only.
        content: Vec<ContentPart>,
        #[serde(default)]
        is_error: bool,
    },
    /// Model reasoning. `signature` must be echoed back to Anthropic unchanged.
    Thinking {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
}

impl ContentPart {
    pub fn text(s: impl Into<String>) -> Self {
        ContentPart::Text { text: s.into() }
    }

    /// Concatenated text of this part (recurses into tool results).
    pub fn plain_text(&self) -> String {
        match self {
            ContentPart::Text { text } => text.clone(),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Usage {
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
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_part_roundtrip() {
        let p = ContentPart::ToolResult {
            tool_use_id: "t1".into(),
            content: vec![ContentPart::text("ok")],
            is_error: false,
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["type"], "tool_result");
        let back: ContentPart = serde_json::from_value(v).unwrap();
        assert_eq!(back, p);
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
