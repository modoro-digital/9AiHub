//! One-command client setup: point AI coding tools at 9AIHub and revert.
//!
//! CONTRACT: [`Env`], [`HubEndpoint`], [`ClientInfo`], [`ConnectReport`],
//! [`clients`], [`connect`], [`disconnect`], [`SUPPORTED`].
#![forbid(unsafe_code)]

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

/// Injectable environment (home dir) so tests never touch the real home.
#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
}

impl Env {
    pub fn from_system() -> Self {
        Self { home: dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")) }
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
    let _ = (env, hub);
    todo!("hub-connect: clients")
}

pub fn connect(env: &Env, client: &str, hub: &HubEndpoint) -> Result<ConnectReport> {
    let _ = (env, client, hub);
    todo!("hub-connect: connect")
}

pub fn disconnect(env: &Env, client: &str) -> Result<ConnectReport> {
    let _ = (env, client);
    todo!("hub-connect: disconnect")
}
