//! Routing policy: model resolution, profiles (tiers), multi-account selection,
//! health/cooldowns, budgets, and upstream error classification.
//!
//! Pure logic: no I/O, time is injected via `now: Instant`.
//! CONTRACT: [`Router`], [`RouterConfig`], [`Profile`], [`Tier`], [`AccountRef`],
//! [`RouteRequest`], [`Attempt`], [`RouteError`], [`ErrorClass`], [`Outcome`],
//! [`AccountHealth`], [`classify`], [`default_profiles`].
#![forbid(unsafe_code)]

use hub_registry::Registry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Prefix that selects a profile, e.g. `hub/balanced`.
pub const PROFILE_PREFIX: &str = "hub/";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier {
    pub name: String,
    /// Ordered `provider/model` targets.
    pub targets: Vec<String>,
    /// Daily spend cap in USD for this tier (None = unlimited).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_budget_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    #[serde(default)]
    pub description: String,
    pub tiers: Vec<Tier>,
}

/// Built-in profiles: `best`, `balanced`, `cheap`.
pub fn default_profiles() -> Vec<Profile> {
    todo!("hub-router: default_profiles")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouterConfig {
    pub profiles: Vec<Profile>,
    /// Profile used when a client sends a model we cannot resolve directly.
    pub default_profile: String,
    /// Glob (`*` wildcard) on the client model name → target (`hub/<profile>` or `provider/model`).
    /// Checked before anything else. Example: `"claude-*" = "hub/balanced"`.
    #[serde(default)]
    pub model_map: BTreeMap<String, String>,
}

impl Default for RouterConfig {
    fn default() -> Self {
        Self { profiles: default_profiles(), default_profile: "balanced".into(), model_map: BTreeMap::new() }
    }
}

/// A configured credential for a provider (the secret itself is not here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountRef {
    pub id: String,
    pub provider: String,
    pub label: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RouteRequest {
    pub model: String,
    pub needs_tools: bool,
    pub needs_vision: bool,
    pub approx_input_tokens: u64,
}

/// One concrete upstream try, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub provider: String,
    pub model: String,
    pub account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Human-readable reason this candidate was chosen / why earlier ones were skipped.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RouteError {
    #[error("unknown model or profile: {0}")]
    UnknownModel(String),
    #[error("no enabled account for: {0}")]
    NoAccounts(String),
    #[error("all candidates unavailable: {}", .0.join("; "))]
    AllUnavailable(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorClass {
    /// 401/403/402: key invalid, revoked, or out of credit → long cooldown on the account.
    Credential,
    /// 429 / quota / rate-limit text → backoff cooldown on account+model.
    RateLimit,
    /// 5xx, 529 overloaded, timeouts, connection errors → short cooldown, try next.
    Transient,
    /// Context window exceeded → no cooldown; try a candidate with larger context.
    ContextOverflow,
    /// Other 4xx caused by the request itself → no cooldown, return error to client.
    Request,
}

impl ErrorClass {
    /// Whether the router should try the next candidate after this error.
    pub fn should_fallback(&self) -> bool {
        !matches!(self, ErrorClass::Request)
    }
}

/// Classify an upstream HTTP error. `status == 0` means a transport error.
pub fn classify(status: u16, body: &str) -> ErrorClass {
    let _ = (status, body);
    todo!("hub-router: classify")
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Success { latency_ms: u64 },
    Failure { class: ErrorClass, retry_after: Option<Duration>, message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountHealth {
    pub account_id: String,
    pub provider: String,
    /// "ok" | "cooldown" | "disabled"
    pub state: String,
    /// Milliseconds until available again (0 if ok).
    pub cooldown_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub latency_ms_ewma: Option<f64>,
    pub successes: u64,
    pub failures: u64,
}

/// Thread-safe router. Wrap in `Arc` and share.
pub struct Router {
    registry: Arc<Registry>,
    // Implementations add interior state (parking_lot::Mutex) here.
    _private: (),
}

impl Router {
    pub fn new(registry: Arc<Registry>, config: RouterConfig) -> Self {
        let _ = config;
        let _ = &registry;
        todo!("hub-router: Router::new")
    }
    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }
    pub fn config(&self) -> RouterConfig {
        todo!("hub-router: Router::config")
    }
    pub fn set_config(&self, config: RouterConfig) {
        let _ = config;
        todo!("hub-router: Router::set_config")
    }
    pub fn set_accounts(&self, accounts: Vec<AccountRef>) {
        let _ = accounts;
        todo!("hub-router: Router::set_accounts")
    }
    /// Ordered attempts for a request. Skips (with reasons) cooling-down accounts,
    /// exhausted budgets and models lacking required capabilities/context.
    pub fn plan(&self, req: &RouteRequest, now: Instant) -> Result<Vec<Attempt>, RouteError> {
        let _ = (req, now);
        todo!("hub-router: Router::plan")
    }
    /// Feed back the result of an attempt.
    pub fn report(&self, attempt: &Attempt, outcome: &Outcome, now: Instant) {
        let _ = (attempt, outcome, now);
        todo!("hub-router: Router::report")
    }
    /// Record spend against the attempt's profile tier for `day` (YYYY-MM-DD).
    /// A new `day` resets all tier spend counters.
    pub fn record_spend(&self, attempt: &Attempt, usd: f64, day: &str) {
        let _ = (attempt, usd, day);
        todo!("hub-router: Router::record_spend")
    }
    pub fn health_snapshot(&self, now: Instant) -> Vec<AccountHealth> {
        let _ = now;
        todo!("hub-router: Router::health_snapshot")
    }
}
