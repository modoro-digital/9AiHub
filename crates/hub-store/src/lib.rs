//! Local persistence: config file (TOML), SQLite usage ledger, secret storage.
//!
//! CONTRACT: [`Paths`], [`Config`], [`Account`], [`RequestLog`], [`Stats`],
//! [`DailyPoint`], [`ProviderStat`], [`Store`], [`SecretStore`].
#![forbid(unsafe_code)]

use hub_router::RouterConfig;
use hub_squeeze::SqueezeConfig;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 31391;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("config: {0}")]
    Config(String),
    #[error("secret store: {0}")]
    Secret(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Filesystem layout. `NINEAIHUB_HOME` overrides everything (single dir).
#[derive(Debug, Clone, PartialEq)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub db_file: PathBuf,
    pub providers_dir: PathBuf,
    pub secrets_file: PathBuf,
}

impl Paths {
    /// OS defaults (via `dirs`) or `NINEAIHUB_HOME`.
    pub fn resolve() -> Self {
        todo!("hub-store: Paths::resolve")
    }
    /// All files under one root (used by tests and NINEAIHUB_HOME).
    pub fn under(root: &Path) -> Self {
        let _ = root;
        todo!("hub-store: Paths::under")
    }
    pub fn ensure_dirs(&self) -> Result<()> {
        todo!("hub-store: Paths::ensure_dirs")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub host: String,
    pub port: u16,
    /// Local key clients and the admin UI must present (`sk-hub-...`).
    pub api_key: String,
    pub router: RouterConfig,
    pub squeeze: SqueezeConfig,
    /// Keep request logs this many days.
    pub retention_days: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: DEFAULT_PORT,
            api_key: String::new(),
            router: RouterConfig::default(),
            squeeze: SqueezeConfig::default(),
            retention_days: 30,
        }
    }
}

impl Config {
    /// Load, or create with defaults + fresh api_key if missing (file mode 0600).
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let _ = path;
        todo!("hub-store: Config::load_or_create")
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let _ = path;
        todo!("hub-store: Config::save (atomic write, 0600)")
    }
    pub fn generate_api_key() -> String {
        todo!("hub-store: Config::generate_api_key (sk-hub- + 32 random alnum)")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub provider: String,
    pub label: String,
    pub enabled: bool,
    /// Override provider base URL (e.g. remote Ollama, Azure-style proxies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    pub created_at_ms: i64,
}

impl Account {
    pub fn to_ref(&self) -> hub_router::AccountRef {
        hub_router::AccountRef {
            id: self.id.clone(),
            provider: self.provider.clone(),
            label: self.label.clone(),
            enabled: self.enabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RequestLog {
    pub id: String,
    pub ts_ms: i64,
    /// Client wire format, e.g. "anthropic-messages".
    pub client_format: String,
    /// Detected client tool from User-Agent ("claude-code", "codex", ...), if any.
    pub client: Option<String>,
    pub requested_model: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub account_id: Option<String>,
    pub profile: Option<String>,
    pub tier: Option<String>,
    pub status: u16,
    pub stream: bool,
    pub latency_ms: u64,
    pub ttft_ms: Option<u64>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: f64,
    pub squeeze_saved_tokens: u64,
    pub saved_usd: f64,
    pub attempts: u32,
    pub route_reason: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProviderStat {
    pub provider: String,
    pub requests: u64,
    pub errors: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DailyPoint {
    /// YYYY-MM-DD (local time)
    pub date: String,
    pub requests: u64,
    pub cost_usd: f64,
    pub saved_tokens: u64,
    pub saved_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Stats {
    pub requests: u64,
    pub errors: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub saved_tokens: u64,
    pub saved_usd: f64,
    pub avg_latency_ms: f64,
    pub by_provider: Vec<ProviderStat>,
}

/// SQLite-backed store. Cheap to clone (shared connection behind a mutex).
#[derive(Clone)]
pub struct Store {
    _private: std::sync::Arc<()>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let _ = path;
        todo!("hub-store: Store::open (create schema, WAL)")
    }
    pub fn open_in_memory() -> Result<Self> {
        todo!("hub-store: Store::open_in_memory")
    }
    pub fn insert_request(&self, log: &RequestLog) -> Result<()> {
        let _ = log;
        todo!()
    }
    pub fn recent_requests(&self, limit: usize) -> Result<Vec<RequestLog>> {
        let _ = limit;
        todo!()
    }
    pub fn stats_since(&self, since_ms: i64) -> Result<Stats> {
        let _ = since_ms;
        todo!()
    }
    pub fn daily_series(&self, days: u32) -> Result<Vec<DailyPoint>> {
        let _ = days;
        todo!()
    }
    /// (profile, tier, usd) spend for a local day YYYY-MM-DD.
    pub fn spend_by_tier(&self, day: &str) -> Result<Vec<(String, String, f64)>> {
        let _ = day;
        todo!()
    }
    pub fn prune_older_than(&self, cutoff_ms: i64) -> Result<usize> {
        let _ = cutoff_ms;
        todo!()
    }
    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        todo!()
    }
    pub fn get_account(&self, id: &str) -> Result<Account> {
        let _ = id;
        todo!()
    }
    pub fn insert_account(&self, acc: &Account) -> Result<()> {
        let _ = acc;
        todo!()
    }
    pub fn update_account(&self, acc: &Account) -> Result<()> {
        let _ = acc;
        todo!()
    }
    pub fn delete_account(&self, id: &str) -> Result<()> {
        let _ = id;
        todo!()
    }
}

/// API-key storage. Prefers the OS keychain; falls back to a 0600 JSON file
/// (headless Linux without Secret Service) or when `NINEAIHUB_SECRETS=file`.
#[derive(Clone)]
pub struct SecretStore {
    _private: std::sync::Arc<()>,
}

impl SecretStore {
    pub fn new(paths: &Paths) -> Self {
        let _ = paths;
        todo!("hub-store: SecretStore::new")
    }
    /// File-only backend (tests, headless).
    pub fn file_only(path: &Path) -> Self {
        let _ = path;
        todo!()
    }
    /// "keychain" or "file"
    pub fn backend(&self) -> &'static str {
        todo!()
    }
    pub fn get(&self, account_id: &str) -> Result<Option<String>> {
        let _ = account_id;
        todo!()
    }
    pub fn set(&self, account_id: &str, secret: &str) -> Result<()> {
        let _ = (account_id, secret);
        todo!()
    }
    pub fn delete(&self, account_id: &str) -> Result<()> {
        let _ = account_id;
        todo!()
    }
}
