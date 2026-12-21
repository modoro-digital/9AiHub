//! Local persistence: config file (TOML), SQLite usage ledger, secret storage.
//!
//! CONTRACT: [`Paths`], [`Config`], [`Account`], [`RequestLog`], [`Stats`],
//! [`DailyPoint`], [`ProviderStat`], [`Store`], [`SecretStore`].
#![forbid(unsafe_code)]

mod fsutil;
mod secrets;
mod store;
#[cfg(test)]
mod tests;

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
        if let Some(home) = std::env::var_os("NINEAIHUB_HOME").filter(|v| !v.is_empty()) {
            return Self::under(Path::new(&home));
        }
        let fallback = || {
            dirs::home_dir()
                .map(|h| h.join(".9aihub"))
                .unwrap_or_else(|| PathBuf::from(".9aihub"))
        };
        let config_dir = dirs::config_dir()
            .map(|d| d.join("9aihub"))
            .unwrap_or_else(fallback);
        let data_dir = dirs::data_dir()
            .map(|d| d.join("9aihub"))
            .unwrap_or_else(fallback);
        Self {
            config_file: config_dir.join("config.toml"),
            providers_dir: config_dir.join("providers"),
            secrets_file: config_dir.join("secrets.json"),
            db_file: data_dir.join("9aihub.db"),
            config_dir,
            data_dir,
        }
    }
    /// All files under one root (used by tests and NINEAIHUB_HOME).
    pub fn under(root: &Path) -> Self {
        Self {
            config_dir: root.to_path_buf(),
            data_dir: root.to_path_buf(),
            config_file: root.join("config.toml"),
            db_file: root.join("9aihub.db"),
            providers_dir: root.join("providers"),
            secrets_file: root.join("secrets.json"),
        }
    }
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [&self.config_dir, &self.data_dir, &self.providers_dir] {
            std::fs::create_dir_all(dir)?;
            fsutil::set_mode(dir, 0o700)?;
        }
        Ok(())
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

/// On-disk shape of [`Config`]: every field optional so that missing sections
/// fall back to defaults without building unrelated defaults eagerly.
#[derive(Deserialize)]
struct ConfigFile {
    host: Option<String>,
    port: Option<u16>,
    api_key: Option<String>,
    router: Option<RouterConfig>,
    squeeze: Option<SqueezeConfig>,
    retention_days: Option<u32>,
}

impl ConfigFile {
    fn into_config(self) -> Config {
        Config {
            host: self.host.unwrap_or_else(|| "127.0.0.1".into()),
            port: self.port.unwrap_or(DEFAULT_PORT),
            api_key: self.api_key.unwrap_or_default(),
            router: self.router.unwrap_or_default(),
            squeeze: self.squeeze.unwrap_or_default(),
            retention_days: self.retention_days.unwrap_or(30),
        }
    }
}

impl Config {
    /// Load, or create with defaults + fresh api_key if missing (file mode 0600).
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let mut cfg = match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let cfg = Config {
                    api_key: Self::generate_api_key(),
                    ..Config::default()
                };
                cfg.save(path)?;
                return Ok(cfg);
            }
            Err(e) => return Err(e.into()),
        };
        if cfg.api_key.trim().is_empty() {
            cfg.api_key = Self::generate_api_key();
            cfg.save(path)?;
        }
        Ok(cfg)
    }

    /// Parse TOML text into a config (missing fields take defaults).
    pub fn parse(text: &str) -> Result<Self> {
        let file: ConfigFile =
            toml::from_str(text).map_err(|e| StoreError::Config(e.to_string()))?;
        Ok(file.into_config())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self).map_err(|e| StoreError::Config(e.to_string()))?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        fsutil::atomic_write(path, text.as_bytes())
    }

    pub fn generate_api_key() -> String {
        use rand::distributions::Alphanumeric;
        use rand::Rng;
        let suffix: String = rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .take(32)
            .map(char::from)
            .collect();
        format!("sk-hub-{suffix}")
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
    conn: std::sync::Arc<parking_lot::Mutex<rusqlite::Connection>>,
}

/// API-key storage. Prefers the OS keychain; falls back to a 0600 JSON file
/// (headless Linux without Secret Service) or when `NINEAIHUB_SECRETS=file`.
#[derive(Clone)]
pub struct SecretStore {
    inner: std::sync::Arc<secrets::Backend>,
}
