//! Squeeze: compress tool-result content in requests to save input tokens.
//!
//! CONTRACT: [`squeeze_request`], [`SqueezeConfig`], [`SqueezeStats`].
//! Rules: never modify results of file-read tools; never make output longer.
#![forbid(unsafe_code)]

use hub_ir::ChatRequest;
use serde::{Deserialize, Serialize};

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
        Self { enabled: true, min_chars: 400, max_chars: 24_000, exempt_tools: vec![] }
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
    /// Names of filters that changed something (deduplicated).
    pub filters: Vec<String>,
}

/// Compress tool results in place. Only the latest turn's tool results are
/// guaranteed to be processed; earlier ones may be processed too (idempotent).
pub fn squeeze_request(req: &mut ChatRequest, cfg: &SqueezeConfig) -> SqueezeStats {
    let _ = (req, cfg);
    todo!("hub-squeeze: squeeze_request")
}
