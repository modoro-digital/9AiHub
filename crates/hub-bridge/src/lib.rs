//! CLI Bridge (ADR-009): use a vendor subscription by running the user's own,
//! installed, unmodified official CLI as a subprocess.
//!
//! Security contract:
//! - This crate never reads, copies, stores, refreshes or proxies any vendor credential,
//!   and it does not know where the vendors keep them. The child inherits the hub's
//!   environment and finds its own login.
//! - The CLI's own tools are disabled or denied as far as each CLI allows
//!   ([`Vendor::args`]). Each run starts in a fresh empty temporary directory.
//! - Every child is killed (whole process group on Unix) and reaped on timeout, on
//!   client disconnect (the [`Session`] is dropped) and on completion.
//!
//! CONTRACT: [`Vendor`], [`BridgeSettings`], [`ToolsPolicy`], [`FailKind`], [`BridgeError`],
//! [`Detection`], [`detect`], [`find_program`], [`build_prompt`], [`Invocation`],
//! [`spawn`], [`Session`], [`Parser`], [`PATH_ENV`].
#![forbid(unsafe_code)]

mod detect;
mod parse;
mod prompt;
mod run;

pub use detect::{detect, find_program, search_path, Detection, PATH_ENV};
pub use parse::{classify_text, Parser};
pub use prompt::build_prompt;
pub use run::{spawn, Invocation, Session, SpawnOptions};

use serde::{Deserialize, Serialize};

/// A CLI whose headless stream format the bridge understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    /// Claude Code (`claude -p --output-format stream-json`).
    Claude,
    /// OpenAI Codex CLI (`codex exec --json`).
    Codex,
    /// Google Gemini CLI (`gemini -p --output-format stream-json`).
    Gemini,
}

/// Model id meaning "whatever the CLI is configured to use" (no `--model` flag).
pub const DEFAULT_MODEL: &str = "default";

/// Closing instruction for Gemini's `-p` (appended to the stdin transcript by the CLI).
const GEMINI_PROMPT_SUFFIX: &str = "Reply to the conversation above as the assistant.";

impl Vendor {
    /// Parse a registry `bridge.vendor` value.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "claude" => Some(Vendor::Claude),
            "codex" => Some(Vendor::Codex),
            "gemini" => Some(Vendor::Gemini),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Vendor::Claude => "claude",
            Vendor::Codex => "codex",
            Vendor::Gemini => "gemini",
        }
    }

    /// Human name of the CLI.
    pub fn cli_name(&self) -> &'static str {
        match self {
            Vendor::Claude => "Claude Code",
            Vendor::Codex => "Codex CLI",
            Vendor::Gemini => "Gemini CLI",
        }
    }

    /// Command-line arguments for one headless, tool-less run. The prompt goes on stdin.
    ///
    /// `model` of `None`, `""`, `"*"` or [`DEFAULT_MODEL`] keeps the CLI's own default.
    pub fn args(&self, model: Option<&str>) -> Vec<String> {
        let model = model
            .map(str::trim)
            .filter(|m| !m.is_empty() && *m != "*" && !m.eq_ignore_ascii_case(DEFAULT_MODEL));
        let mut a: Vec<String> = Vec::new();
        let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));
        match self {
            // https://code.claude.com/docs/en/cli-reference and
            // https://code.claude.com/docs/en/headless (verified 2026-12-21):
            // - `-p` print mode reads the prompt from stdin.
            // - `--output-format stream-json` requires `--verbose`.
            // - `--include-partial-messages` adds `stream_event` text deltas.
            // - `--tools ""` disables every built-in tool; `--disallowedTools "*"` removes every
            //   tool including MCP ones; `--strict-mcp-config` without `--mcp-config` loads no
            //   MCP servers; `--permission-mode dontAsk` denies anything not pre-approved;
            //   `--no-session-persistence` keeps the run off disk.
            // - Not `--bare`: bare mode ignores the claude.ai login (subscription).
            // Variadic flags (`--tools`, `--disallowedTools`) are each followed by another
            // `--flag` so they cannot swallow later arguments.
            Vendor::Claude => {
                push(&[
                    "-p",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                    "--tools",
                    "",
                    "--disallowedTools",
                    "*",
                    "--strict-mcp-config",
                    "--permission-mode",
                    "dontAsk",
                    "--no-session-persistence",
                ]);
                if let Some(m) = model {
                    push(&["--model", m]);
                }
            }
            // https://github.com/openai/codex/blob/main/codex-rs/exec/src/cli.rs (verified
            // 2026-12-21): `--json` prints JSONL events; `--sandbox read-only`
            // (codex-rs/utils/cli/src/sandbox_mode_cli_arg.rs); `--skip-git-repo-check`
            // because the temp dir is not a repo; `--ephemeral` persists no session files;
            // `-` reads the prompt from stdin.
            Vendor::Codex => {
                push(&[
                    "exec",
                    "--json",
                    "--sandbox",
                    "read-only",
                    "--skip-git-repo-check",
                    "--ephemeral",
                    "--color",
                    "never",
                ]);
                if let Some(m) = model {
                    push(&["--model", m]);
                }
                push(&["-"]);
            }
            // https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/cli-reference.md and
            // docs/cli/headless.md (verified 2026-12-21): `-p` forces headless mode and is
            // appended to stdin input; `--output-format stream-json` emits JSONL;
            // `--approval-mode default` denies tools that need confirmation in headless mode
            // (docs/reference/policy-engine.md: `ask_user` is treated as `deny`).
            Vendor::Gemini => {
                push(&[
                    "--output-format",
                    "stream-json",
                    "--approval-mode",
                    "default",
                ]);
                if let Some(m) = model {
                    push(&["--model", m]);
                }
                push(&["--prompt", GEMINI_PROMPT_SUFFIX]);
            }
        }
        a
    }
}

/// What to do with a request that carries client tools (ADR-009 §7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolsPolicy {
    /// Skip the bridge; routing falls through to the next candidate (default).
    #[default]
    Skip,
    /// Answer in plain text without the tools.
    Ignore,
}

/// Per-bridge user settings (`[bridges.<provider-id>]` in `config.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeSettings {
    /// Off until the user enables the bridge explicitly.
    pub enabled: bool,
    /// Max CLI processes running at once for this bridge.
    pub max_concurrency: u32,
    /// Overall time limit for one run, in seconds.
    pub timeout_secs: u64,
    /// Requests that carry client tools.
    pub tools: ToolsPolicy,
    /// Absolute path of the CLI, overriding the `PATH` lookup. Settable only in the config
    /// file (never over the admin API).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

pub const DEFAULT_CONCURRENCY: u32 = 2;
pub const DEFAULT_TIMEOUT_SECS: u64 = 300;

impl Default for BridgeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            max_concurrency: DEFAULT_CONCURRENCY,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            tools: ToolsPolicy::Skip,
            command: None,
        }
    }
}

impl BridgeSettings {
    /// `max_concurrency` clamped to 1..=16.
    pub fn concurrency(&self) -> u32 {
        self.max_concurrency.clamp(1, 16)
    }
    /// `timeout_secs` clamped to 5 s..=1 h.
    pub fn timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.timeout_secs.clamp(5, 3600))
    }
}

/// Failure class, mirrored onto the router's error classes by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailKind {
    /// The CLI is not signed in (or not installed): cool the bridge down, fall back.
    Credential,
    /// Subscription usage or rate limit: model cooldown, fall back.
    RateLimit,
    /// Anything else (crash, timeout, unparsable output): short cooldown, fall back.
    Transient,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct BridgeError {
    pub kind: FailKind,
    pub message: String,
}

impl BridgeError {
    pub fn new(kind: FailKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    pub fn transient(message: impl Into<String>) -> Self {
        Self::new(FailKind::Transient, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_never_carry_prompt_and_restrict_tools() {
        let c = Vendor::Claude.args(None);
        assert_eq!(c[0], "-p");
        for f in [
            "--tools",
            "--disallowedTools",
            "--strict-mcp-config",
            "--no-session-persistence",
        ] {
            assert!(c.iter().any(|a| a == f), "{f}");
        }
        assert!(!c.iter().any(|a| a == "--bare"));
        assert!(!c.iter().any(|a| a == "--model"));
        // A variadic flag is always followed by another flag.
        let i = c.iter().position(|a| a == "--disallowedTools").unwrap();
        assert!(c[i + 2].starts_with("--"));
        assert_eq!(
            Vendor::Claude
                .args(Some("sonnet"))
                .last()
                .map(String::as_str),
            Some("sonnet")
        );
        assert!(!Vendor::Claude
            .args(Some("*"))
            .contains(&"--model".to_string()));
        assert!(!Vendor::Claude
            .args(Some("DEFAULT"))
            .contains(&"--model".to_string()));

        let x = Vendor::Codex.args(Some("gpt-5"));
        assert_eq!(&x[..2], &["exec", "--json"]);
        assert!(x.windows(2).any(|w| w == ["--sandbox", "read-only"]));
        assert_eq!(x.last().map(String::as_str), Some("-"));

        let g = Vendor::Gemini.args(None);
        assert!(g
            .windows(2)
            .any(|w| w == ["--output-format", "stream-json"]));
        assert!(g.windows(2).any(|w| w == ["--approval-mode", "default"]));
        assert!(!g.iter().any(|a| a == "yolo"));
    }

    #[test]
    fn settings_defaults_and_clamps() {
        let s: BridgeSettings = serde_json::from_str("{}").unwrap();
        assert!(!s.enabled, "bridges are disabled by default");
        assert_eq!(s.max_concurrency, 2);
        assert_eq!(s.tools, ToolsPolicy::Skip);
        let s = BridgeSettings {
            max_concurrency: 0,
            timeout_secs: 1,
            ..Default::default()
        };
        assert_eq!(s.concurrency(), 1);
        assert_eq!(s.timeout().as_secs(), 5);
        assert_eq!(Vendor::parse("codex"), Some(Vendor::Codex));
        assert_eq!(Vendor::parse("cursor"), None);
    }
}
