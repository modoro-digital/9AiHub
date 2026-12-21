//! Squeeze: compress tool-result content in requests to save input tokens.
//!
//! CONTRACT: [`squeeze_request`], [`SqueezeConfig`], [`SqueezeStats`].
//! Rules: never modify results of file-read tools; never make output longer;
//! be a deterministic pure function of each tool result (see
//! [`SQUEEZE_VERSION`] and the prompt-caching note on [`squeeze_request`]);
//! never take the process down (a panicking filter falls back to the
//! original text, recorded as the `panic-guard` filter).
//!
//! Pipeline per tool-result text (see [`pipeline::squeeze_text`]):
//! `normalize` → one shape filter (`git-diff`, `git-status`, `git-log`,
//! `test-output`, `build-log`, `listing`, `grep`) → `dedupe` → `truncate`.
#![forbid(unsafe_code)]

pub mod detect;
pub mod exempt;
pub mod filters;
pub mod normalize;
pub mod pipeline;
pub mod truncate;
mod util;

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use hub_ir::{ChatRequest, ContentPart};
use serde::{Deserialize, Serialize};

pub use pipeline::{squeeze_text, Squeezed};

/// Version of Squeeze's output format. Bump it whenever any filter changes
/// what it produces for some input.
///
/// Squeeze output is a pure function of (tool-result text, command hint,
/// [`SqueezeConfig`], `SQUEEZE_VERSION`). Providers key their prompt cache on
/// the exact bytes we send, so as long as these stay the same, re-squeezing
/// the same history every turn yields identical bytes and cache hits stay
/// valid. Changing the config or upgrading to a build with a different
/// version invalidates a cached prefix once (one cache write), after which
/// hits resume.
pub const SQUEEZE_VERSION: u32 = 2;

/// Filter name recorded in [`SqueezeStats::filters`] when squeezing a tool
/// result panicked and the original text was kept.
pub const PANIC_GUARD: &str = "panic-guard";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SqueezeConfig {
    pub enabled: bool,
    /// Tool results shorter than this (chars) are left alone.
    pub min_chars: usize,
    /// Hard cap (chars) for a single tool result after filtering; head+tail kept.
    pub max_chars: usize,
    /// Extra tool names to exempt (case-insensitive), in addition to built-in read tools.
    pub exempt_tools: Vec<String>,
}

impl Default for SqueezeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_chars: 400,
            max_chars: 24_000,
            exempt_tools: vec![],
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SqueezeStats {
    pub chars_before: u64,
    pub chars_after: u64,
    /// chars saved / 4, rounded down.
    pub est_tokens_saved: u64,
    pub results_seen: u32,
    pub results_squeezed: u32,
    /// Always 0 since [`SQUEEZE_VERSION`] 2. Kept for serde compatibility
    /// with stored stats: earlier versions skipped tool results inside the
    /// cached prompt prefix. Squeeze is deterministic, so every eligible
    /// result is now processed and the cached prefix still matches byte for
    /// byte from one turn to the next.
    #[serde(default)]
    pub results_cache_protected: u32,
    /// Names of filters that changed something (deduplicated).
    pub filters: Vec<String>,
}

/// Compress every eligible tool result in place (all turns, not just the
/// latest one).
///
/// Prompt caching: `cache_control` breakpoints do not stop Squeeze. The
/// provider caches the exact bytes we send, and the squeezed form of a tool
/// result depends only on that result's text, its command, the config and
/// [`SQUEEZE_VERSION`]. Clients resend the same history every turn, so we
/// send the same squeezed bytes every turn and the cached prefix keeps
/// matching. `cache_control` markers themselves are left in place.
pub fn squeeze_request(req: &mut ChatRequest, cfg: &SqueezeConfig) -> SqueezeStats {
    let mut stats = SqueezeStats::default();
    if !cfg.enabled {
        return stats;
    }
    // tool_use id -> (tool name, shell command if any)
    let mut tools: HashMap<String, (String, Option<String>)> = HashMap::new();
    for msg in req.messages.iter_mut() {
        for part in msg.content.iter_mut() {
            match part {
                ContentPart::ToolUse {
                    id, name, input, ..
                } => {
                    tools.insert(id.clone(), (name.clone(), exempt::command_of(input)));
                }
                ContentPart::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                    ..
                } => {
                    stats.results_seen += 1;
                    let Some((name, command)) = tools.get(tool_use_id.as_str()) else {
                        // Unknown origin: it could be a file read, so leave it alone.
                        continue;
                    };
                    if exempt::is_exempt(name, command.as_deref(), &cfg.exempt_tools) {
                        continue;
                    }
                    if *is_error && result_chars(content) < ERROR_MIN_CHARS {
                        continue;
                    }
                    let hint = command.as_deref().unwrap_or(name.as_str());
                    squeeze_result(content, hint, cfg, &mut stats);
                }
                _ => {}
            }
        }
    }
    stats.est_tokens_saved = stats.chars_before.saturating_sub(stats.chars_after) / 4;
    stats
}

/// Error results shorter than this are always passed through verbatim.
const ERROR_MIN_CHARS: usize = 4000;

fn result_chars(content: &[ContentPart]) -> usize {
    content
        .iter()
        .map(|p| match p {
            ContentPart::Text { text, .. } => util::char_len(text),
            _ => 0,
        })
        .sum()
}

fn squeeze_result(
    content: &mut [ContentPart],
    hint: &str,
    cfg: &SqueezeConfig,
    stats: &mut SqueezeStats,
) {
    let mut changed = false;
    for part in content.iter_mut() {
        let ContentPart::Text { text, .. } = part else {
            continue; // images and anything else stay as they are
        };
        let before = util::char_len(text);
        stats.chars_before += before as u64;
        if before < cfg.min_chars {
            stats.chars_after += before as u64;
            continue;
        }
        let out = match guarded_squeeze(text, hint, cfg.max_chars) {
            Some(out) => out,
            None => {
                // A filter panicked: keep the original text (Squeeze is pure,
                // so nothing else was touched) and say so in the stats.
                note_filter(stats, PANIC_GUARD);
                stats.chars_after += before as u64;
                continue;
            }
        };
        if out.text != *text {
            changed = true;
            for f in out.filters {
                note_filter(stats, f);
            }
            *text = out.text;
        }
        stats.chars_after += util::char_len(text) as u64;
    }
    if changed {
        stats.results_squeezed += 1;
    }
}

fn note_filter(stats: &mut SqueezeStats, name: &str) {
    if !stats.filters.iter().any(|x| x == name) {
        stats.filters.push(name.to_string());
    }
}

/// Hint that makes [`guarded_squeeze`] panic, to test the guard.
#[cfg(test)]
const TEST_PANIC_HINT: &str = "__hub_squeeze_test_panic__";

/// [`squeeze_text`] behind `catch_unwind`: `None` if it panicked. Needs
/// `panic = "unwind"` (the workspace release profile sets it).
fn guarded_squeeze(text: &str, hint: &str, max_chars: usize) -> Option<Squeezed> {
    catch_unwind(AssertUnwindSafe(|| {
        #[cfg(test)]
        if hint == TEST_PANIC_HINT {
            panic!("injected squeeze panic");
        }
        squeeze_text(text, Some(hint), max_chars)
    }))
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_ir::{Message, Role};

    #[test]
    fn panic_guard_keeps_original_text() {
        let original = "x\n".repeat(500);
        let mut req = ChatRequest {
            messages: vec![
                Message {
                    role: Role::Assistant,
                    content: vec![ContentPart::tool_use(
                        "t1",
                        "Bash",
                        serde_json::json!({ "command": TEST_PANIC_HINT }),
                    )],
                },
                Message {
                    role: Role::User,
                    content: vec![ContentPart::tool_result(
                        "t1",
                        vec![ContentPart::text(original.clone())],
                        false,
                    )],
                },
            ],
            ..Default::default()
        };
        let stats = squeeze_request(&mut req, &SqueezeConfig::default());
        assert_eq!(stats.filters, vec![PANIC_GUARD.to_string()]);
        assert_eq!(stats.results_squeezed, 0);
        assert_eq!(stats.chars_before, stats.chars_after);
        let ContentPart::ToolResult { content, .. } = &req.messages[1].content[0] else {
            panic!("tool result expected");
        };
        assert_eq!(content[0], ContentPart::text(original));
    }
}
