//! Prove (ADR-016): replay the user's own commits on several models through the
//! hub and grade each attempt with the commit's original tests.
//!
//! CONTRACT:
//! - [`scan`]: walk git history, pick and verify tasks (spends nothing, sends nothing).
//! - [`sandbox`]: throwaway exports ([`Workspace`]) and the [`Sandbox`] backends.
//! - [`plan`]: attempt plan, cost estimate and the paid-run gate.
//! - [`agent`]: the built-in harness (`9aihub-mini/1`), host side, tools in the sandbox.
//! - [`grade`]: apply an attempt's patch to a fresh export and run the original tests.
//! - [`runner`]: the attempt loop (hub key, ledger check, retries, persistence).
//! - [`report`]: per-model pass rate with Wilson intervals, cost per pass, median time.
#![forbid(unsafe_code)]

pub mod agent;
pub mod detect;
pub mod git;
pub mod grade;
pub mod plan;
pub mod report;
pub mod runner;
pub mod sandbox;
pub mod scan;
pub mod select;

pub use sandbox::{Sandbox, SandboxKind, Workspace};

/// Harness id recorded with every run.
pub const HARNESS: &str = "9aihub-mini/1";
/// `run` refuses with fewer saved tasks than this (spec §1).
pub const MIN_TASKS: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum ProveError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("git: {0}")]
    Git(String),
    #[error("store: {0}")]
    Store(#[from] hub_store::StoreError),
    #[error("sandbox: {0}")]
    Sandbox(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, ProveError>;

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
