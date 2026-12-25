//! Local persistence: config file (TOML), SQLite usage ledger, secret storage.
//!
//! CONTRACT: [`Paths`], [`Config`], [`Account`], [`RequestLog`], [`Stats`],
//! [`DailyPoint`], [`ProviderStat`], [`Store`], [`SecretStore`], and the
//! analytics types in [`analytics`] ([`Insights`], [`SeriesPoint`],
//! [`BreakdownRow`], [`RouteStat`], [`Dimension`]).
#![forbid(unsafe_code)]

mod accounts;
pub mod analytics;
pub mod catalog;
pub mod decision;
mod fsutil;
pub mod protect;
pub mod prove;
pub mod quota;
mod sealed;
mod secrets;
mod server;
mod store;
pub use accounts::{
    lockout_ms, ApiKey, AuditEntry, KeyLimits, KeyUsage, LoginFailure, Session, User, UserRole,
    LOCKOUT_AFTER, LOCKOUT_BASE_MS, LOCKOUT_MAX_MS,
};
pub use analytics::{BreakdownRow, Dimension, Insight, Insights, RouteStat, SeriesPoint};
pub use catalog::{CatalogConfig, CATALOG_AUTO_UPDATE_ENV};
pub use decision::{DecisionConfig, DecisionProvider, DECISION_KEY_ID};
pub use protect::{BlockStatus, GuardConfig, GuardMode, ShieldConfig, ShieldMode};
pub use prove::{ProveAttempt, ProveConfig, ProveRun, ProveTask};
pub use quota::{AccountUsage, ManualLimits, QuotaConfig, QuotaWindows};
pub use sealed::{SecretsKey, SECRETS_KEY_ENV, SECRETS_KEY_FILE_ENV};
pub use secrets::{recorded_backend, BACKEND_MARKER_FILE};
pub use server::{
    ServerConfig, ServerMode, TrustedProxy, FREE_INCLUDE_TRIAL_ENV, PUBLIC_URL_ENV, SERVER_ENV,
    TRUSTED_PROXIES_ENV,
};
#[cfg(test)]
mod tests;

use hub_bridge::BridgeSettings;
use hub_router::RouterConfig;
use hub_squeeze::SqueezeConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
    /// Local proxy key that AI clients present on `/v1/*` (`sk-hub-...`).
    /// It is written into client config files, so it grants proxy access only.
    pub api_key: String,
    /// Admin token for `/api/*` (`sk-hub-admin-...`). Never written to client
    /// configs; the desktop app gets it over IPC and the CLI reads it from this file.
    pub admin_token: String,
    pub router: RouterConfig,
    pub squeeze: SqueezeConfig,
    /// Keep request logs this many days.
    pub retention_days: u32,
    /// Read-only viewer token for `/view/api/*` (`sk-hub-view-...`). Absent
    /// (sharing off) until `9aihub share` or the desktop toggle creates one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewer_token: Option<String>,
    /// Extra `Host` names (e.g. a tunnel hostname) accepted for the viewer
    /// (`/view/*`) and the static web UI only. `/api/*` and `/v1/*` never
    /// accept them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_hosts: Vec<String>,
    /// CLI Bridge settings per bridge provider id (`[bridges.claude-cli]`, ADR-009).
    /// A bridge missing here is disabled.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bridges: BTreeMap<String, BridgeSettings>,
    /// Public access through Cloudflare (ADR-008). Off by default.
    #[serde(default)]
    pub public: PublicConfig,
    /// Server mode (ADR-010): VPS / Docker behind a reverse proxy. Off by default.
    #[serde(default, skip_serializing_if = "ServerConfig::is_default")]
    pub server: ServerConfig,
    /// Built-in profiles introduced after this config was written that have already been
    /// added to `router.profiles` once (see [`PROFILES_ADDED_LATER`]). A profile the user
    /// deletes afterwards stays deleted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles_added: Vec<String>,
    /// Quota tracking (ADR-011): manual limits and the key-info opt-in.
    #[serde(default)]
    pub quota: QuotaConfig,
    /// Signed model & price catalog (ADR-013). Auto-update on by default.
    #[serde(default, skip_serializing_if = "CatalogConfig::is_default")]
    pub catalog: CatalogConfig,
    /// Runaway Guard (ADR-015).
    #[serde(default, skip_serializing_if = "GuardConfig::is_default")]
    pub guard: GuardConfig,
    /// Secret Shield (ADR-015).
    #[serde(default, skip_serializing_if = "ShieldConfig::is_default")]
    pub shield: ShieldConfig,
    /// Prove (ADR-016).
    #[serde(default, skip_serializing_if = "ProveConfig::is_default")]
    pub prove: ProveConfig,
    /// Decision router (ADR-017). Experimental, off by default.
    #[serde(default, skip_serializing_if = "DecisionConfig::is_default")]
    pub decision: DecisionConfig,
}

/// How the hub is exposed publicly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PublicMode {
    /// Named Cloudflare Tunnel on the owner's domain.
    #[default]
    Named,
    /// `cloudflared tunnel --url` (random `*.trycloudflare.com` host).
    Quick,
}

/// Public access settings (ADR-008). Cloudflare tokens live in the secret
/// store, never here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PublicConfig {
    /// Master switch: the public hostname passes the Host allowlist and
    /// `cloudflared` runs only while this is true.
    pub enabled: bool,
    pub mode: PublicMode,
    /// Public hostname, e.g. `hub.example.com` (named mode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tunnel_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_record_id: Option<String>,
    /// Accept the owner's local proxy key on the public hostname (off by default).
    pub allow_owner_key: bool,
}

impl PublicConfig {
    /// Every host name that is public (named hostname + quick tunnel hosts).
    pub fn hosts<'a>(&'a self, view_hosts: &'a [String]) -> impl Iterator<Item = &'a str> {
        self.hostname
            .as_deref()
            .into_iter()
            .chain(view_hosts.iter().map(String::as_str))
    }
}

/// Built-in profiles added after 0.1.0. Configs saved earlier persist their profile list,
/// so these are appended once on load.
pub const PROFILES_ADDED_LATER: &[&str] =
    &[hub_router::FREE_PROFILE, hub_router::SUBSCRIPTION_PROFILE];

impl Default for Config {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: DEFAULT_PORT,
            api_key: String::new(),
            admin_token: String::new(),
            router: RouterConfig::default(),
            squeeze: SqueezeConfig::default(),
            retention_days: 30,
            viewer_token: None,
            view_hosts: Vec::new(),
            bridges: BTreeMap::new(),
            public: PublicConfig::default(),
            server: ServerConfig::default(),
            profiles_added: PROFILES_ADDED_LATER.iter().map(|s| s.to_string()).collect(),
            quota: QuotaConfig::default(),
            catalog: CatalogConfig::default(),
            guard: GuardConfig::default(),
            shield: ShieldConfig::default(),
            prove: ProveConfig::default(),
            decision: DecisionConfig::default(),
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
    admin_token: Option<String>,
    router: Option<RouterConfig>,
    squeeze: Option<SqueezeConfig>,
    retention_days: Option<u32>,
    viewer_token: Option<String>,
    view_hosts: Option<Vec<String>>,
    bridges: Option<BTreeMap<String, BridgeSettings>>,
    public: Option<PublicConfig>,
    server: Option<ServerConfig>,
    profiles_added: Option<Vec<String>>,
    quota: Option<QuotaConfig>,
    catalog: Option<CatalogConfig>,
    guard: Option<GuardConfig>,
    shield: Option<ShieldConfig>,
    prove: Option<ProveConfig>,
    decision: Option<DecisionConfig>,
}

impl ConfigFile {
    fn into_config(self) -> Config {
        Config {
            host: self.host.unwrap_or_else(|| "127.0.0.1".into()),
            port: self.port.unwrap_or(DEFAULT_PORT),
            api_key: self.api_key.unwrap_or_default(),
            admin_token: self.admin_token.unwrap_or_default(),
            router: self.router.unwrap_or_default(),
            squeeze: self.squeeze.unwrap_or_default(),
            retention_days: self.retention_days.unwrap_or(30),
            viewer_token: self
                .viewer_token
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty()),
            view_hosts: self.view_hosts.unwrap_or_default(),
            bridges: self.bridges.unwrap_or_default(),
            public: self.public.unwrap_or_default(),
            server: self.server.unwrap_or_default(),
            profiles_added: self.profiles_added.unwrap_or_default(),
            quota: self.quota.unwrap_or_default(),
            catalog: self.catalog.unwrap_or_default(),
            guard: self.guard.unwrap_or_default(),
            shield: self.shield.unwrap_or_default(),
            prove: self.prove.unwrap_or_default(),
            decision: self.decision.unwrap_or_default(),
        }
    }
}

impl Config {
    /// Load, or create with defaults + fresh api_key/admin_token if missing (file mode 0600).
    /// A config without an `admin_token` (older versions) gets one generated and saved.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let mut cfg = match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let cfg = Config {
                    api_key: Self::generate_api_key(),
                    admin_token: Self::generate_admin_token(),
                    ..Config::default()
                };
                cfg.save(path)?;
                return Ok(cfg);
            }
            Err(e) => return Err(e.into()),
        };
        let mut changed = false;
        if cfg.api_key.trim().is_empty() {
            cfg.api_key = Self::generate_api_key();
            changed = true;
        }
        if cfg.admin_token.trim().is_empty() || cfg.admin_token == cfg.api_key {
            cfg.admin_token = Self::generate_admin_token();
            changed = true;
        }
        // A viewer token must never equal a privileged credential.
        if cfg
            .viewer_token
            .as_ref()
            .is_some_and(|v| *v == cfg.api_key || *v == cfg.admin_token)
        {
            cfg.viewer_token = None;
            changed = true;
        }
        if cfg.add_new_builtin_profiles() {
            changed = true;
        }
        if changed {
            cfg.save(path)?;
        }
        Ok(cfg)
    }

    /// Append built-in profiles from [`PROFILES_ADDED_LATER`] that this config has never
    /// seen (e.g. `hub/free` for configs saved by 0.1.0). Returns `true` when it changed.
    pub fn add_new_builtin_profiles(&mut self) -> bool {
        let mut changed = false;
        for id in PROFILES_ADDED_LATER {
            if self.profiles_added.iter().any(|s| s == id) {
                continue;
            }
            let present = self
                .router
                .profiles
                .iter()
                .any(|p| p.id.eq_ignore_ascii_case(id));
            if !present {
                if let Some(p) = hub_router::default_profiles()
                    .into_iter()
                    .find(|p| p.id == *id)
                {
                    self.router.profiles.push(p);
                }
            }
            self.profiles_added.push(id.to_string());
            changed = true;
        }
        changed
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
        format!("sk-hub-{}", random_suffix())
    }

    /// Fresh admin token (`sk-hub-admin-` + 32 alphanumerics).
    pub fn generate_admin_token() -> String {
        format!("{ADMIN_TOKEN_PREFIX}{}", random_suffix())
    }

    /// Fresh viewer token (`sk-hub-view-` + 32 alphanumerics).
    pub fn generate_viewer_token() -> String {
        format!("{VIEWER_TOKEN_PREFIX}{}", random_suffix())
    }

    /// Create a viewer token if none exists. Returns `true` when one was created.
    pub fn ensure_viewer_token(&mut self) -> bool {
        if self.viewer_token.as_deref().is_some_and(|t| !t.is_empty()) {
            return false;
        }
        self.viewer_token = Some(Self::generate_viewer_token());
        true
    }

    /// Settings of bridge `id` (defaults, i.e. disabled, when absent).
    pub fn bridge(&self, id: &str) -> BridgeSettings {
        self.bridges.get(id).cloned().unwrap_or_default()
    }

    /// Record an extra viewer `Host` name (normalised, de-duplicated).
    /// Returns `true` when the list changed.
    pub fn add_view_host(&mut self, host: &str) -> bool {
        let h = normalize_host(host);
        if h.is_empty() || self.view_hosts.iter().any(|x| normalize_host(x) == h) {
            return false;
        }
        self.view_hosts.push(h);
        true
    }
}

/// `https://Name.example:443/x` → `name.example` (scheme, port, path and a
/// trailing dot removed, lowercased). IPv6 literals keep no brackets.
pub fn normalize_host(host: &str) -> String {
    let mut h = host.trim();
    if let Some((_, rest)) = h.split_once("://") {
        h = rest;
    }
    let h = h.split(['/', '?', '#']).next().unwrap_or("");
    let h = h.rsplit_once('@').map_or(h, |(_, r)| r);
    let name = if let Some(rest) = h.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else if h.matches(':').count() == 1 {
        h.split(':').next().unwrap_or("")
    } else {
        h
    };
    name.trim_end_matches('.').to_ascii_lowercase()
}

/// Prefix of [`Config::viewer_token`].
pub const VIEWER_TOKEN_PREFIX: &str = "sk-hub-view-";

/// Prefix of hub-issued `/v1` keys (ADR-008).
pub const HUB_KEY_PREFIX: &str = "sk-hub-u-";

/// Prefix of [`Config::admin_token`].
pub const ADMIN_TOKEN_PREFIX: &str = "sk-hub-admin-";

/// `n` random alphanumerics from the OS-seeded CSPRNG.
pub fn random_token(n: usize) -> String {
    use rand::distributions::Alphanumeric;
    use rand::Rng;
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(n)
        .map(char::from)
        .collect()
}

fn random_suffix() -> String {
    use rand::distributions::Alphanumeric;
    use rand::Rng;
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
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
    /// How the request was paid for: `Some("subscription")` for CLI-bridge requests
    /// (ADR-009, cost reported as 0); `None` for metered API usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing: Option<String>,
    /// Hub-issued API key (`api_keys.id`) that made the request (ADR-008).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
}

/// [`RequestLog::billing`] value of CLI-bridge requests.
pub const BILLING_SUBSCRIPTION: &str = "subscription";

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
#[serde(default)]
pub struct Stats {
    pub requests: u64,
    pub errors: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    /// Tokens removed by Squeeze before the request went upstream.
    pub saved_tokens: u64,
    pub saved_usd: f64,
    pub avg_latency_ms: f64,
    pub by_provider: Vec<ProviderStat>,
    /// Prompt-cache reads reported by upstreams.
    pub cache_read_tokens: u64,
    /// Prompt-cache writes reported by upstreams.
    pub cache_write_tokens: u64,
    /// `cache_read_tokens + cache_write_tokens`.
    pub cached_tokens: u64,
    /// Median latency of successful requests (ms; 0 when none).
    pub p50_latency_ms: u64,
    /// 95th percentile latency of successful requests (ms; 0 when none).
    pub p95_latency_ms: u64,
    /// `errors / requests` (0..1).
    pub error_rate: f64,
    /// Requests that needed more than one upstream attempt.
    pub fallbacks: u64,
    /// `fallbacks / requests` (0..1).
    pub fallback_rate: f64,
}

/// SQLite-backed store. Cheap to clone (shared connection behind a mutex).
#[derive(Clone)]
pub struct Store {
    conn: std::sync::Arc<parking_lot::Mutex<rusqlite::Connection>>,
}

/// API-key storage. Prefers the OS keychain; falls back to a 0600 JSON file
/// (headless Linux without Secret Service) or when `NINEAIHUB_SECRETS=file`.
/// The backend chosen on first use is recorded next to `secrets.json`
/// (`secrets-backend`) and reused on later runs; a secret missing from the
/// chosen backend is looked up in the other one and migrated.
#[derive(Clone)]
pub struct SecretStore {
    inner: std::sync::Arc<secrets::Inner>,
}
