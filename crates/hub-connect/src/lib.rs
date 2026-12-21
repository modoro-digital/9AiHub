//! One-command client setup: point AI coding tools at 9AIHub and revert.
//!
//! CONTRACT: [`Env`], [`HubEndpoint`], [`ClientInfo`], [`ConnectReport`],
//! [`clients`], [`connect`], [`disconnect`], [`SUPPORTED`].
//!
//! Safety model (see `.10x/decisions/senior-engineer/9aihub-mvp.md`):
//! * the first time we modify a file it is copied to `<file>.9aihub.bak`;
//! * every write is atomic (temp file + rename) and keeps permissions;
//! * what we changed (and the values we overwrote) is recorded in a sidecar
//!   `<file>.9aihub.json`, so `disconnect` removes only our keys and restores
//!   overwritten values, without clobbering later user edits;
//! * a user file that does not parse is never overwritten.
#![forbid(unsafe_code)]

mod clients_impl;
mod doc;
mod fsutil;
mod ojson;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("unknown client: {0}")]
    UnknownClient(String),
    #[error("{0} must be configured manually: {1}")]
    Manual(String, String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot parse {path}: {message}")]
    Parse { path: String, message: String },
}

pub type Result<T> = std::result::Result<T, ConnectError>;

/// Client ids, in display order.
pub const SUPPORTED: &[&str] = &["claude-code", "codex", "opencode", "cline", "cursor"];

/// Injectable environment (home dir, PATH) so tests never touch the real home.
#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
    /// Directories searched for client binaries (`claude`, `codex`, ...).
    /// `None` means "use the process `PATH`".
    pub path_dirs: Option<Vec<PathBuf>>,
}

impl Env {
    pub fn from_system() -> Self {
        Self {
            home: dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")),
            path_dirs: None,
        }
    }

    /// Hermetic environment rooted at `home` with an empty binary search path
    /// (use [`Env::with_path_dirs`] to add some).
    pub fn with_home(home: impl Into<PathBuf>) -> Self {
        Self {
            home: home.into(),
            path_dirs: Some(Vec::new()),
        }
    }

    pub fn with_path_dirs(mut self, dirs: Vec<PathBuf>) -> Self {
        self.path_dirs = Some(dirs);
        self
    }

    pub(crate) fn find_binary(&self, name: &str) -> Option<PathBuf> {
        match &self.path_dirs {
            Some(d) => fsutil::find_in_dirs(name, d),
            None => fsutil::find_in_dirs(name, &fsutil::system_path_dirs()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubEndpoint {
    /// e.g. `http://127.0.0.1:31391`
    pub base_url: String,
    pub api_key: String,
    /// Model clients should request by default, e.g. `hub/balanced`.
    pub default_model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub id: String,
    pub name: String,
    /// Tool appears to be installed (config dir or binary found).
    pub detected: bool,
    /// Our settings are currently applied.
    pub connected: bool,
    /// "auto" (we edit config) or "manual" (we show instructions).
    pub mode: String,
    pub config_path: Option<String>,
    /// Copy-paste setup instructions (always present; used for manual clients).
    pub instructions: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ConnectReport {
    pub client: String,
    pub changed_files: Vec<String>,
    pub backups: Vec<String>,
    pub message: String,
}

pub fn clients(env: &Env, hub: &HubEndpoint) -> Vec<ClientInfo> {
    SUPPORTED
        .iter()
        .filter_map(|id| clients_impl::info(env, id, hub))
        .collect()
}

pub fn connect(env: &Env, client: &str, hub: &HubEndpoint) -> Result<ConnectReport> {
    clients_impl::connect(env, client, hub)
}

pub fn disconnect(env: &Env, client: &str) -> Result<ConnectReport> {
    clients_impl::disconnect(env, client)
}
