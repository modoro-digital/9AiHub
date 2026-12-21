//! Squeeze: compress tool-result content in requests to save input tokens.
//!
//! CONTRACT: [`squeeze_request`], [`SqueezeConfig`], [`SqueezeStats`].
//! Rules: never modify results of file-read tools; never make output longer;
//! never modify tool results inside the provider's cached prompt prefix (at or
//! before the last `cache_control` breakpoint).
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

use hub_ir::{CacheBreakpoint, ChatRequest, ContentPart};
use serde::{Deserialize, Serialize};

pub use pipeline::{squeeze_text, Squeezed};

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
    /// Results left untouched because they sit inside the cached prompt
    /// prefix (at or before the last `cache_control` breakpoint).
    #[serde(default)]
    pub results_cache_protected: u32,
    /// Names of filters that changed something (deduplicated).
    pub filters: Vec<String>,
}

/// Compress tool results in place. Only the latest turn's tool results are
/// guaranteed to be processed; earlier ones may be processed too (idempotent).
///
/// Prompt caching: when the request carries `cache_control` breakpoints, tool
/// results at or before the last one (in message order) belong to the cached
/// prefix. Changing them would invalidate the provider cache and cost far more
/// than squeezing saves, so only results strictly after it are processed.
/// Breakpoints in `tools`/`system` precede every message, so they protect
/// nothing here.
pub fn squeeze_request(req: &mut ChatRequest, cfg: &SqueezeConfig) -> SqueezeStats {
    let mut stats = SqueezeStats::default();
    if !cfg.enabled {
        return stats;
    }
    let barrier = match req.last_cache_breakpoint() {
        Some(CacheBreakpoint::Message { message, part }) => Some((message, part)),
        _ => None,
    };
    // tool_use id -> (tool name, shell command if any)
    let mut tools: HashMap<String, (String, Option<String>)> = HashMap::new();
    for (mi, msg) in req.messages.iter_mut().enumerate() {
        for (pi, part) in msg.content.iter_mut().enumerate() {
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
                    if barrier.is_some_and(|b| (mi, pi) <= b) {
                        stats.results_cache_protected += 1;
                        continue;
                    }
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
        let out = squeeze_text(text, Some(hint), cfg.max_chars);
        if out.text != *text {
            changed = true;
            for f in out.filters {
                if !stats.filters.iter().any(|x| x == f) {
                    stats.filters.push(f.to_string());
                }
            }
            *text = out.text;
        }
        stats.chars_after += util::char_len(text) as u64;
    }
    if changed {
        stats.results_squeezed += 1;
    }
}
