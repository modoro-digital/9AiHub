//! One-command client setup: point AI coding tools at 9AIHub and revert.
//!
//! CONTRACT: [`Env`], [`HubEndpoint`], [`ClientInfo`], [`ConnectReport`],
//! [`clients`], [`connect`], [`disconnect`], [`SUPPORTED`].
//! Additive: [`ConnectOptions`] + [`connect_with`] (per-client model
//! mapping), [`client_details`] / [`ClientDetails`] / [`ModelSlot`],
//! [`preview_instructions`].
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
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("unknown client: {0}")]
    UnknownClient(String),
    #[error("{0} must be configured manually: {1}")]
    Manual(String, String),
    /// Bad [`ConnectOptions`] (unknown model setting, malformed model id).
    #[error("{0}")]
    Invalid(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot parse {path}: {message}")]
    Parse { path: String, message: String },
}

pub type Result<T> = std::result::Result<T, ConnectError>;

/// Client ids, in display order. Short aliases (`dsh` for
/// `deepseek-harness`) are accepted by [`connect`], [`disconnect`] and friends.
pub const SUPPORTED: &[&str] = &[
    "claude-code",
    "codex",
    "opencode",
    "qwen-code",
    "droid",
    "deepseek-harness",
    "cline",
    "kilo-code",
    "roo-code",
    "continue",
    "zed",
    "crush",
    "goose",
    "aider",
    "cursor",
];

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
    /// One-line description of the tool.
    #[serde(default)]
    pub description: String,
    /// Official docs for the settings 9AIHub writes or shows.
    #[serde(default)]
    pub docs_url: String,
    /// The tool has model settings that can be mapped to 9AIHub targets
    /// (see [`ClientDetails::slots`]).
    #[serde(default)]
    pub mappable: bool,
}

/// A model setting of a client (e.g. Claude Code's Opus tier) that can be
/// pointed at any 9AIHub target (`hub/best`, `zai/glm-5.4`, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSlot {
    /// Key for [`ConnectOptions::model_overrides`], e.g. `opus`.
    pub key: String,
    pub label: String,
    pub description: String,
    /// Where it lives in the client's config, e.g. `env.ANTHROPIC_DEFAULT_OPUS_MODEL`.
    pub setting: String,
    /// Model used when no override is given (`None`: the client decides).
    pub default: Option<String>,
    /// Value currently in the client's config, if any.
    pub value: Option<String>,
    /// 9AIHub set this value (it is recorded in the sidecar and restored on
    /// disconnect).
    pub managed: bool,
}

/// [`ClientInfo`] plus model mapping details, for one client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientDetails {
    #[serde(flatten)]
    pub info: ClientInfo,
    /// `anthropic` (Messages API at the hub root) or `openai` (`/v1`).
    pub protocol: String,
    /// The URL the tool is pointed at.
    pub endpoint: String,
    pub slots: Vec<ModelSlot>,
    /// Overrides 9AIHub currently applies (slot key -> model).
    pub model_overrides: BTreeMap<String, String>,
}

/// Options for [`connect_with`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ConnectOptions {
    /// Slot key ([`ModelSlot::key`]) -> 9AIHub model id. Empty values are
    /// ignored. A re-connect applies exactly this set: overrides set by an
    /// earlier connect and missing now are undone (previous value restored).
    #[serde(default)]
    pub model_overrides: BTreeMap<String, String>,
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

/// Connect with default models (no overrides). Same as [`connect_with`] with
/// [`ConnectOptions::default`].
pub fn connect(env: &Env, client: &str, hub: &HubEndpoint) -> Result<ConnectReport> {
    let client = clients_impl::canonical(client);
    clients_impl::connect(env, client, hub, &ConnectOptions::default())
}

/// Connect, mapping the client's model settings per `opts`.
pub fn connect_with(
    env: &Env,
    client: &str,
    hub: &HubEndpoint,
    opts: &ConnectOptions,
) -> Result<ConnectReport> {
    clients_impl::connect(env, clients_impl::canonical(client), hub, opts)
}

/// One client with its model settings and current values.
pub fn client_details(env: &Env, client: &str, hub: &HubEndpoint) -> Result<ClientDetails> {
    clients_impl::details(env, clients_impl::canonical(client), hub)
}

/// Copy-paste instructions with `opts` applied; nothing is written.
pub fn preview_instructions(
    client: &str,
    hub: &HubEndpoint,
    opts: &ConnectOptions,
) -> Result<String> {
    clients_impl::preview(clients_impl::canonical(client), hub, opts)
}

pub fn disconnect(env: &Env, client: &str) -> Result<ConnectReport> {
    clients_impl::disconnect(env, clients_impl::canonical(client))
}
