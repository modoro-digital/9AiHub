//! IR request → one plain-text prompt (system + flattened transcript).
//!
//! Client tools are never passed to the CLI. When the tools policy is `ignore`, earlier
//! tool calls and results are rendered as text so the model keeps the context.

use hub_ir::{ChatRequest, ContentPart, Role};

/// Longest tool input/result rendered into the transcript (characters).
const MAX_TOOL_TEXT: usize = 8_000;

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}… [truncated]", &s[..i]),
        None => s.to_string(),
    }
}

fn render_part(p: &ContentPart, out: &mut Vec<String>) {
    match p {
        ContentPart::Text { text, .. } => {
            if !text.trim().is_empty() {
                out.push(text.clone());
            }
        }
        ContentPart::Image { .. } => out.push("[image omitted]".into()),
        ContentPart::ToolUse { name, input, .. } => out.push(format!(
            "[called tool `{name}` with {}]",
            clip(&input.to_string(), MAX_TOOL_TEXT)
        )),
        ContentPart::ToolResult {
            content, is_error, ..
        } => {
            let text: Vec<String> = content.iter().map(ContentPart::plain_text).collect();
            let label = if *is_error {
                "tool error"
            } else {
                "tool result"
            };
            out.push(format!(
                "[{label}]\n{}",
                clip(&text.join("\n"), MAX_TOOL_TEXT)
            ));
        }
        // Reasoning is not replayed.
        ContentPart::Thinking { .. } | ContentPart::RedactedThinking { .. } => {}
    }
}

/// Flatten `req` into one prompt for the CLI's stdin.
///
/// A single user turn with no system text is passed as-is. Otherwise the prompt is the
/// system text followed by a `[User]` / `[Assistant]` transcript and a closing instruction.
pub fn build_prompt(req: &ChatRequest) -> String {
    let system: Vec<String> = req
        .system
        .iter()
        .map(ContentPart::plain_text)
        .filter(|t| !t.trim().is_empty())
        .collect();
    let turns: Vec<(Role, String)> = req
        .messages
        .iter()
        .filter_map(|m| {
            let mut parts = Vec::new();
            for p in &m.content {
                render_part(p, &mut parts);
            }
            (!parts.is_empty()).then(|| (m.role, parts.join("\n\n")))
        })
        .collect();

    if system.is_empty() && turns.len() == 1 && turns[0].0 == Role::User {
        return turns[0].1.clone();
    }
    let mut out = String::new();
    if !system.is_empty() {
        out.push_str("[System]\n");
        out.push_str(&system.join("\n\n"));
        out.push_str("\n\n");
    }
    for (role, text) in &turns {
        out.push_str(match role {
            Role::User => "[User]\n",
            Role::Assistant => "[Assistant]\n",
        });
        out.push_str(text);
        out.push_str("\n\n");
    }
    out.push_str(
        "[Instructions]\nYou are the assistant in the conversation above. Follow the [System] \
         text if present and reply to the last [User] message. Reply with the message text \
         only, without a role label.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_ir::{Message, Tool};
    use serde_json::json;

    #[test]
    fn single_user_turn_is_verbatim() {
        let r = ChatRequest {
            messages: vec![Message::user_text("hi there")],
            ..Default::default()
        };
        assert_eq!(build_prompt(&r), "hi there");
    }

    #[test]
    fn transcript_with_system_and_tools_flattened() {
        let r = ChatRequest {
            system: vec![ContentPart::text("Be terse.")],
            messages: vec![
                Message::user_text("list files"),
                Message {
                    role: Role::Assistant,
                    content: vec![ContentPart::tool_use("t1", "ls", json!({"path": "."}))],
                },
                Message {
                    role: Role::User,
                    content: vec![ContentPart::tool_result(
                        "t1",
                        vec![ContentPart::text("a.rs\nb.rs")],
                        false,
                    )],
                },
            ],
            tools: vec![Tool::new("ls", None, json!({}))],
            ..Default::default()
        };
        let p = build_prompt(&r);
        assert!(p.starts_with("[System]\nBe terse.\n\n[User]\nlist files"));
        assert!(p.contains("[Assistant]\n[called tool `ls` with {\"path\":\".\"}]"));
        assert!(p.contains("[tool result]\na.rs\nb.rs"));
        assert!(p.ends_with("without a role label.\n"));
        // Tool definitions are never rendered.
        assert!(!p.contains("input_schema"));
    }

    #[test]
    fn long_tool_output_is_clipped() {
        let big = "x".repeat(MAX_TOOL_TEXT + 50);
        let r = ChatRequest {
            messages: vec![
                Message::user_text("a"),
                Message {
                    role: Role::User,
                    content: vec![ContentPart::tool_result(
                        "t",
                        vec![ContentPart::text(big)],
                        true,
                    )],
                },
            ],
            ..Default::default()
        };
        let p = build_prompt(&r);
        assert!(p.contains("[tool error]"));
        assert!(p.contains("… [truncated]"));
    }
}
