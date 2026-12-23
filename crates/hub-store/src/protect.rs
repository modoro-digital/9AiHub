//! `[guard]` (Runaway Guard) and `[shield]` (Secret Shield) settings (ADR-015).

use serde::{Deserialize, Serialize};

/// What the Runaway Guard does when a session trips a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GuardMode {
    /// No checks.
    Off,
    /// Warn only (route note, header, dashboard event); never block.
    Warn,
    /// Warn on the first trigger, block after `block_after` strikes.
    #[default]
    Block,
}

/// HTTP status of a block answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BlockStatus {
    /// 429 + `x-should-retry: false`, except 400 for the Responses API (Codex).
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "429")]
    TooManyRequests,
    #[serde(rename = "400")]
    BadRequest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuardConfig {
    pub mode: GuardMode,
    /// Identical trailing assistant turns (tool call + args + result, or text) that count as a loop.
    pub repeat_turns: u32,
    /// Requests per minute in one session above which it counts as runaway (0 = off).
    pub max_rpm: u32,
    /// Tokens (input + cache + output) per session (0 = off). Hub keys can override.
    pub session_tokens: u64,
    /// USD per session (0 = off). Hub keys can override.
    pub session_usd: f64,
    /// Triggered requests (the first one warns) before the session is blocked.
    pub block_after: u32,
    /// How long a block lasts unless resumed.
    pub cooldown_secs: u64,
    /// Sessions idle this long are forgotten.
    pub idle_secs: u64,
    /// At most this many sessions are tracked (oldest dropped).
    pub max_sessions: usize,
    pub block_status: BlockStatus,
}

impl Default for GuardConfig {
    fn default() -> Self {
        Self {
            mode: GuardMode::Block,
            repeat_turns: 6,
            max_rpm: 120,
            session_tokens: 50_000_000,
            session_usd: 20.0,
            block_after: 3,
            cooldown_secs: 600,
            idle_secs: 3600,
            max_sessions: 10_000,
            block_status: BlockStatus::Auto,
        }
    }
}

impl GuardConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ShieldMode {
    Off,
    /// Replace secrets with placeholders; never put them back.
    Mask,
    /// Mask, and restore placeholders in the answer (text and tool-call args).
    #[default]
    MaskRestore,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ShieldConfig {
    pub mode: ShieldMode,
    /// Regexes: a detected value that matches one is left alone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowlist: Vec<String>,
    /// Hub-key requests cannot opt out with `x-9aihub-shield: off`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mandatory_for_hub_keys: bool,
}

impl ShieldConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_defaults() {
        #[derive(Deserialize)]
        struct W {
            #[serde(default)]
            guard: GuardConfig,
            #[serde(default)]
            shield: ShieldConfig,
        }
        let w: W = toml::from_str(
            "[guard]\nmode = \"warn\"\nrepeat_turns = 4\nblock_status = \"400\"\n\
             [shield]\nmode = \"mask\"\nallowlist = [\"^sk-test-\"]\n",
        )
        .unwrap();
        assert_eq!(w.guard.mode, GuardMode::Warn);
        assert_eq!(w.guard.repeat_turns, 4);
        assert_eq!(w.guard.max_rpm, 120);
        assert_eq!(w.guard.block_status, BlockStatus::BadRequest);
        assert_eq!(w.shield.mode, ShieldMode::Mask);
        assert_eq!(w.shield.allowlist, vec!["^sk-test-"]);
        let d: W = toml::from_str("").unwrap();
        assert!(d.guard.is_default() && d.shield.is_default());
        assert_eq!(d.shield.mode, ShieldMode::MaskRestore);
    }
}
