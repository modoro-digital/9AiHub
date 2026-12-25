//! Routing policy: model resolution, profiles (tiers), multi-account selection,
//! health/cooldowns, budgets, and upstream error classification.
//!
//! Pure logic: no I/O, time is injected via `now: Instant`.
//! CONTRACT: [`Router`], [`RouterConfig`], [`Profile`], [`Tier`], [`AccountRef`],
//! [`RouteRequest`], [`Attempt`], [`RouteError`], [`ErrorClass`], [`Outcome`],
//! [`AccountHealth`], [`classify`], [`default_profiles`].
#![forbid(unsafe_code)]

mod combo;
pub mod quota;
mod sticky;

pub use combo::{
    allow_glob, explicitly_granted, find_combo, valid_combo_name, validate_combo, validate_combos,
    Combo, ComboStrategy, ComboTarget, TargetClass, MAX_COMBO_TARGETS, MAX_COMBO_WEIGHT,
};
pub use quota::{parse_rate_limit_headers, parse_reset, RateWindow};
pub use sticky::{StickyConfig, StickyTarget};

use hub_registry::{Capability, Registry};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Prefix that selects a profile, e.g. `hub/balanced`.
pub const PROFILE_PREFIX: &str = "hub/";

/// Id of the built-in free-tier profile (`hub/free`). Requests routed through it are
/// costed at $0 for models listed in a provider's `[free_tier]`
/// (see `hub_registry::Registry::cost_on_tier`).
pub const FREE_PROFILE: &str = "free";
/// Id of the built-in profile that tries CLI bridges first (ADR-009).
pub const SUBSCRIPTION_PROFILE: &str = "subscription";

/// Providers whose free access is a personal trial, skipped by `hub/free` when the hub
/// runs as a shared server (ADR-010 server mode, ADR-014). The admin can opt back in
/// with `[server] free_include_trial_providers = true`.
///
/// - NVIDIA API Catalog (build.nvidia.com): the API Trial Terms of Service allow use
///   "for internal testing and evaluation purposes, not in production" (§1.4), "without
///   use … in production" (§1.2), and forbid making the service "available to others"
///   (§4.2). <https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf>
/// - Cohere trial keys: not for production or commercial use (<https://cohere.com/pricing>);
///   trial keys are for testing and proofs of concept (<https://docs.cohere.com/docs/cohere-faqs>).
pub const SERVER_FREE_EXCLUDED: &[(&str, &str)] = &[
    (
        "nvidia",
        "NVIDIA API Catalog trial terms allow internal testing and evaluation only, not \
         production or sharing (server mode; set [server] free_include_trial_providers to \
         override)",
    ),
    (
        "cohere",
        "Cohere trial keys are not for production or commercial use (server mode; set \
         [server] free_include_trial_providers to override)",
    ),
];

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

/// Built-in profiles: `best`, `balanced`, `subscription` (CLI bridges first, ADR-009;
/// no other profile includes bridges), `cheap`, `free`.
///
/// Every target is a `provider/model` pair listed in the built-in registry
/// (enforced by tests). Model ids were verified on 2026-12-21 (Claude 5.6: 2026-12-25); see `/providers`.
pub fn default_profiles() -> Vec<Profile> {
    fn tier(name: &str, targets: &[&str]) -> Tier {
        Tier {
            name: name.into(),
            targets: targets.iter().map(|t| t.to_string()).collect(),
            daily_budget_usd: None,
        }
    }
    let cheap_targets = [
        "deepseek/deepseek-v4-pro",
        "deepseek/deepseek-flash",
        "openrouter/deepseek/deepseek-v4-pro-0813",
        "openrouter/deepseek/deepseek-v4.1-flash-1214",
        "gemini/gemini-3.8-flash",
        "anthropic/claude-haiku-5-5",
        "openai/gpt-6-luna",
        "openrouter/anthropic/claude-haiku-5.5",
        "openrouter/openai/gpt-6-luna",
    ];
    let local_targets = ["ollama/qwen3-coder", "ollama/qwen3.5"];
    let balanced_primary = [
        "anthropic/claude-sonnet-5-6",
        "anthropic/claude-sonnet-5-5",
        "openai/gpt-6.2-sol",
        "gemini/gemini-helium",
        "openrouter/anthropic/claude-sonnet-5.6",
        "openrouter/anthropic/claude-sonnet-5.5",
        "openrouter/openai/gpt-6.2-sol",
        "openrouter/google/gemini-helium",
    ];
    // `hub/free`: only models listed in a provider's `[free_tier]` (enforced by tests),
    // strongest free coding models first, then local models.
    let free_targets = [
        "nvidia/moonshotai/kimi-k3",
        "nvidia/deepseek-ai/deepseek-v4-pro",
        "openrouter/z-ai/glm-5.3:free",
        "nvidia/z-ai/glm-5.3",
        "gemini/gemini-3.8-flash",
        "cerebras/qwen-3.8-27b",
        "groq/qwen/qwen3.8-27b",
        "cohere/command-a-plus-05-2026",
        "cerebras/gpt-oss-120b",
        "groq/openai/gpt-oss-120b",
        "sambanova/gpt-oss-120b",
        "requesty/google/gemma-4-31b-it",
        "gemini/gemini-3.5-flash-lite",
    ];
    vec![
        Profile {
            id: "best".into(),
            description:
                "Strongest models first; falls back to the next-strongest only on failure.".into(),
            tiers: vec![
                tier(
                    "frontier",
                    &[
                        "anthropic/claude-fable-5-2",
                        "openai/gpt-6.3-astra",
                        "gemini/gemini-4-carbon",
                        "openrouter/anthropic/claude-fable-5.2",
                        "openrouter/openai/gpt-6.3-astra",
                        "openrouter/google/gemini-4-carbon",
                    ],
                ),
                tier(
                    "strong",
                    &[
                        "anthropic/claude-opus-5-6",
                        "anthropic/claude-opus-5-5",
                        "gemini/gemini-4-argon",
                        "openrouter/anthropic/claude-opus-5.6",
                        "openrouter/anthropic/claude-opus-5.5",
                    ],
                ),
            ],
        },
        Profile {
            id: "balanced".into(),
            description: "Strong mid-size models, then cheap providers, then local models.".into(),
            tiers: vec![
                tier("primary", &balanced_primary),
                tier("cheap", &cheap_targets),
                tier("local", &local_targets),
            ],
        },
        Profile {
            id: SUBSCRIPTION_PROFILE.into(),
            description: "Your subscriptions via their official CLIs first (CLI Bridge, opt-in, \
                          text-only, local requests only), then the balanced tiers."
                .into(),
            tiers: vec![
                tier(
                    "subscription",
                    &[
                        "claude-cli/default",
                        "codex-cli/default",
                        "gemini-cli/default",
                    ],
                ),
                tier("primary", &balanced_primary),
                tier("cheap", &cheap_targets),
                tier("local", &local_targets),
            ],
        },
        Profile {
            id: "cheap".into(),
            description: "Cheapest capable models first, then local models.".into(),
            tiers: vec![
                tier(
                    "cheap",
                    &[
                        "deepseek/deepseek-flash",
                        "openrouter/deepseek/deepseek-v4.1-flash-1214",
                        "anthropic/claude-haiku-5-5",
                        "openai/gpt-6-luna",
                        "openrouter/anthropic/claude-haiku-5.5",
                        "openrouter/openai/gpt-6-luna",
                        "gemini/gemini-3.5-flash-lite",
                        "deepseek/deepseek-v4-pro",
                    ],
                ),
                tier("local", &local_targets),
            ],
        },
        Profile {
            id: FREE_PROFILE.into(),
            description: "Official free tiers only (Gemini, Groq, Cerebras, NVIDIA, OpenRouter \
                          :free, Cohere, SambaNova, Requesty), strongest coding models first, \
                          then local models. Usage is costed at $0."
                .into(),
            tiers: vec![tier("free", &free_targets), tier("local", &local_targets)],
        },
    ]
}

/// Every field is optional when deserializing: a hand-written `[router]`
/// table may omit `profiles` (→ [`default_profiles`]), `default_profile`
/// (→ `"balanced"`) and `model_map` (→ empty).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RouterConfig {
    pub profiles: Vec<Profile>,
    /// Profile used when a client sends a model we cannot resolve directly.
    pub default_profile: String,
    /// Glob (`*` wildcard) on the client model name → target (`hub/<profile>` or `provider/model`).
    /// Checked before anything else. Example: `"claude-*" = "hub/balanced"`.
    pub model_map: BTreeMap<String, String>,
    /// User-named model aliases (ADR-012), e.g. `my-coder` → ordered targets.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub combos: Vec<Combo>,
    /// Session stickiness (ADR-014): follow-up turns prefer the previous account + model.
    #[serde(skip_serializing_if = "StickyConfig::is_default")]
    pub sticky: StickyConfig,
    /// Turn tool calls that a model wrote as text into real tool calls (ADR-014).
    #[serde(skip_serializing_if = "is_true")]
    pub recover_tool_calls: bool,
    /// Treat an empty 200 answer as a failure and try the next candidate (ADR-014).
    #[serde(skip_serializing_if = "is_true")]
    pub empty_reply_failover: bool,
}

fn is_true(b: &bool) -> bool {
    *b
}

impl Default for RouterConfig {
    fn default() -> Self {
        Self {
            profiles: default_profiles(),
            default_profile: "balanced".into(),
            model_map: BTreeMap::new(),
            combos: Vec::new(),
            sticky: StickyConfig::default(),
            recover_tool_calls: true,
            empty_reply_failover: true,
        }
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
    /// The request came straight from this computer (loopback peer, no proxy headers).
    /// CLI-bridge providers (ADR-009) are only planned when this is true.
    pub local: bool,
    /// Hub-key model allowlist (globs). When set and the model is a combo, only the
    /// combo targets matching it are planned, unless the list names the combo exactly
    /// (ADR-012). `None` = no restriction.
    pub allowed_models: Option<Vec<String>>,
    /// Opaque session hash (ADR-014). When set and stickiness is on, the account + model
    /// that served this session's previous turn goes first if it is still usable.
    pub session: Option<String>,
    /// Decision-model verdict for a `decision` combo (ADR-017), made by the caller
    /// before planning. `None` (or `class: None`) = hard targets first.
    pub decision: Option<RouteDecision>,
}

/// What the decision model said about a request (ADR-017). The router does no I/O; the
/// server asks the decider and passes the verdict in.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteDecision {
    /// Class to try first; `None` when there is no usable verdict (hard first).
    pub class: Option<TargetClass>,
    /// Route-reason note, e.g. `decision: easy (confidence 0.92, jev-1.14.0, 84 ms)`.
    /// Must not contain prompt text.
    pub note: String,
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

/// A candidate skipped only because its account+model is cooling down after
/// a rate limit or transient error (see [`Router::plan_or_cooling`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CoolingCandidate {
    /// The attempt that would have been made.
    pub attempt: Attempt,
    /// Time until the cooldown expires.
    pub remaining: Duration,
    /// [`ErrorClass::RateLimit`] or [`ErrorClass::Transient`].
    pub class: ErrorClass,
}

/// Why [`Router::plan_or_cooling`] produced no attempts.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanFailure {
    pub error: RouteError,
    /// Candidates blocked only by a model cooldown, soonest-available first.
    /// Accounts in a credential cooldown are never listed.
    pub cooling: Vec<CoolingCandidate>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RouteError {
    #[error("unknown model or profile: {0}")]
    UnknownModel(String),
    #[error("no enabled account for: {0}")]
    NoAccounts(String),
    #[error("all candidates unavailable: {}", .0.join("; "))]
    AllUnavailable(Vec<String>),
    /// Every target of a combo is outside the caller's model allowlist.
    #[error("{0}")]
    NotAllowed(String),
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

const CONTEXT_PHRASES: &[&str] = &[
    "context length",
    "context_length_exceeded",
    "prompt is too long",
    "maximum context",
    "too many tokens",
    "exceeds the context window",
    "context window",
];

const QUOTA_PHRASES: &[&str] = &[
    "insufficient_quota",
    "quota exceeded",
    "exceeded your current quota",
    "credit balance",
    "insufficient credits",
    "insufficient balance",
];

fn contains_any(haystack_lower: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack_lower.contains(n))
}

/// Classify an upstream HTTP error. `status == 0` means a transport error.
pub fn classify(status: u16, body: &str) -> ErrorClass {
    let body = body.to_ascii_lowercase();
    let overflow = contains_any(&body, CONTEXT_PHRASES);
    let quota = contains_any(&body, QUOTA_PHRASES);
    match status {
        401..=403 => ErrorClass::Credential,
        429 if quota => ErrorClass::Credential,
        429 => ErrorClass::RateLimit,
        0 | 408 | 500..=599 if overflow => ErrorClass::ContextOverflow,
        0 | 408 | 500..=599 => ErrorClass::Transient,
        400 | 413 | 422 if overflow => ErrorClass::ContextOverflow,
        // e.g. Anthropic returns 400 "credit balance is too low".
        400..=499 if quota => ErrorClass::Credential,
        400..=499 => ErrorClass::Request,
        _ => ErrorClass::Transient,
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Success {
        latency_ms: u64,
    },
    Failure {
        class: ErrorClass,
        retry_after: Option<Duration>,
        message: String,
    },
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
    /// Highest known quota use of this account (0–100), from provider headers or a
    /// manual limit (ADR-011).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_used_pct: Option<f64>,
    /// Milliseconds until that quota window resets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_reset_ms: Option<u64>,
    /// `headers` or `manual`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_source: Option<String>,
}

/// A manual quota state computed by the server from its own request log (ADR-011).
#[derive(Debug, Clone, PartialEq)]
pub struct ManualQuota {
    /// Highest use across the configured limits, `0.0..=1.0+`.
    pub used_fraction: f64,
    /// Time until the window with the highest use resets.
    pub resets_in: Duration,
    /// A limit is reached: skip the account until `resets_in` passes.
    pub exhausted: bool,
    /// Human-readable summary, e.g. `daily requests 100/100`.
    pub detail: String,
}

/// One provider-reported window as seen by [`Router::quota_snapshot`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowSnapshot {
    pub model: String,
    pub name: String,
    pub limit: Option<u64>,
    pub remaining: Option<u64>,
    /// 0–100 when limit and remaining are known.
    pub used_pct: Option<f64>,
    pub reset_in_ms: Option<u64>,
    pub observed_ago_ms: u64,
}

/// Quota state of one account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountQuotaSnapshot {
    pub account_id: String,
    pub provider: String,
    pub windows: Vec<WindowSnapshot>,
    /// Manual-limit use 0–100 (None when no manual limit applies).
    pub manual_used_pct: Option<f64>,
    pub manual_reset_in_ms: Option<u64>,
    pub manual_detail: Option<String>,
    /// The account is skipped until its quota resets.
    pub exhausted: bool,
}

/// Accounts at or above this fraction of a known quota window go to the back of the
/// rotation (deprioritised, not skipped).
pub const QUOTA_DEPRIORITIZE_AT: f64 = 0.9;
/// Longest a header-reported reset can park an account+model.
const QUOTA_RESET_CAP: Duration = Duration::from_secs(25 * 3600);

/// Maximum attempts returned by [`Router::plan`].
pub const MAX_ATTEMPTS: usize = 8;
/// Fraction of a model's context window a request may use before it is skipped.
const CONTEXT_HEADROOM: f64 = 0.95;
const EWMA_ALPHA: f64 = 0.3;
const RATE_LIMIT_BASE: Duration = Duration::from_secs(2);
const RATE_LIMIT_CAP: Duration = Duration::from_secs(240);
/// Upper bound on an upstream `Retry-After`, so a bogus header cannot park a key for days.
const RETRY_AFTER_CAP: Duration = Duration::from_secs(3600);
const TRANSIENT_BASE: Duration = Duration::from_secs(5);
const TRANSIENT_CAP: Duration = Duration::from_secs(60);
const CREDENTIAL_COOLDOWN: Duration = Duration::from_secs(10 * 60);
const QUOTA_COOLDOWN: Duration = Duration::from_secs(60 * 60);
const LAST_ERROR_MAX_CHARS: usize = 300;

#[derive(Debug, Default)]
struct Health {
    /// Whole-account cooldown (credential problems).
    account_until: Option<Instant>,
    /// Per-model cooldowns (rate limits, transient errors).
    model_until: HashMap<String, Instant>,
    /// Consecutive rate-limit failures per model (drives exponential backoff).
    rate_streak: HashMap<String, u32>,
    /// Consecutive transient failures per model.
    transient_streak: HashMap<String, u32>,
    /// Why each model is cooling down (RateLimit or Transient).
    model_class: HashMap<String, ErrorClass>,
    last_error: Option<String>,
    ewma: Option<f64>,
    successes: u64,
    failures: u64,
    /// Provider rate-limit windows per model, from response headers (ADR-011).
    windows: HashMap<String, ModelWindows>,
    /// Manual limit state and the account-level block it implies.
    manual: Option<(ManualQuota, Instant)>,
    quota_until: Option<Instant>,
}

#[derive(Debug, Clone)]
struct StoredWindow {
    name: String,
    limit: Option<u64>,
    remaining: Option<u64>,
    reset_at: Option<Instant>,
}

impl StoredWindow {
    /// Window as of `now`: a reset that has passed restores the full limit.
    fn current(&self, now: Instant) -> (Option<u64>, Option<f64>, Option<Duration>) {
        match self.reset_at {
            Some(r) if r <= now => (self.limit, self.limit.map(|_| 0.0), None),
            _ => {
                let used = match (self.limit, self.remaining) {
                    (Some(l), Some(rem)) if l > 0 => {
                        Some((1.0 - rem as f64 / l as f64).clamp(0.0, 1.0))
                    }
                    _ => None,
                };
                (
                    self.remaining,
                    used,
                    self.reset_at.map(|r| r.saturating_duration_since(now)),
                )
            }
        }
    }
}

#[derive(Debug, Clone)]
struct ModelWindows {
    observed: Instant,
    windows: Vec<StoredWindow>,
}

impl Health {
    fn remaining(until: Option<Instant>, now: Instant) -> Duration {
        until
            .map(|u| u.saturating_duration_since(now))
            .unwrap_or_default()
    }
    fn account_remaining(&self, now: Instant) -> Duration {
        Self::remaining(self.account_until, now).max(self.quota_remaining(now))
    }
    /// Remaining time of a manual-quota block.
    fn quota_remaining(&self, now: Instant) -> Duration {
        Self::remaining(self.quota_until, now)
    }
    /// Header windows of `model` that are at zero with a pending reset: the latest reset.
    fn header_exhausted_until(&self, model: &str, now: Instant) -> Option<Instant> {
        self.windows.get(model).and_then(|mw| {
            mw.windows
                .iter()
                .filter(|w| w.remaining == Some(0))
                .filter_map(|w| w.reset_at)
                .filter(|r| *r > now)
                .max()
        })
    }
    /// Highest known quota use (`0.0..=1.0`) for `model` (or any model when `None`),
    /// with the reset of that window and its source.
    fn quota_pressure(
        &self,
        model: Option<&str>,
        now: Instant,
    ) -> Option<(f64, Option<Duration>, &'static str)> {
        let mut best: Option<(f64, Option<Duration>, &'static str)> = None;
        let mut consider = |used: f64, reset: Option<Duration>, src: &'static str| {
            if best.is_none_or(|(b, _, _)| used > b) {
                best = Some((used, reset, src));
            }
        };
        for (m, mw) in &self.windows {
            if model.is_some_and(|x| x != m) {
                continue;
            }
            for w in &mw.windows {
                let (_, used, reset) = w.current(now);
                if let Some(u) = used {
                    consider(u, reset, "headers");
                }
            }
        }
        if let Some((mq, at)) = &self.manual {
            let elapsed = now.saturating_duration_since(*at);
            if mq.resets_in > elapsed {
                consider(
                    mq.used_fraction.max(0.0),
                    Some(mq.resets_in - elapsed),
                    "manual",
                );
            }
        }
        best
    }
    fn model_remaining(&self, model: &str, now: Instant) -> Duration {
        Self::remaining(self.model_until.get(model).copied(), now)
    }
    fn max_remaining(&self, now: Instant) -> Duration {
        self.model_until
            .values()
            .map(|u| u.saturating_duration_since(now))
            .fold(self.account_remaining(now), Duration::max)
    }
}

#[derive(Debug, Default)]
struct Spend {
    day: String,
    by_tier: HashMap<(String, String), f64>,
    /// Estimated cost of in-flight requests per budgeted tier (see [`Router::reserve`]).
    reserved: HashMap<(String, String), f64>,
}

#[derive(Debug)]
struct State {
    config: RouterConfig,
    accounts: Vec<AccountRef>,
    round_robin: HashMap<String, u64>,
    health: HashMap<String, Health>,
    spend: Spend,
    sticky: sticky::StickyCache,
    /// Providers skipped in `hub/free` (ADR-014, server mode), with the reason.
    free_excluded: Vec<(String, String)>,
}

/// A resolved group of targets: one profile tier, or a direct model.
#[derive(Debug, Clone)]
struct Group {
    profile: Option<String>,
    tier: Option<String>,
    budget: Option<f64>,
    targets: Vec<(String, String)>,
}

#[derive(Debug)]
enum Resolved {
    Profile(String),
    Direct(Vec<(String, String)>),
}

/// Case-insensitive glob with `*` wildcards.
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] != '*' && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn ceil_secs(d: Duration) -> u64 {
    let s = d.as_secs();
    if d.subsec_nanos() > 0 {
        s + 1
    } else {
        s
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((idx, _)) => format!("{}…", &s[..idx]),
        None => s.to_string(),
    }
}

/// Thread-safe router. Wrap in `Arc` and share.
pub struct Router {
    /// Swappable so provider files can be added at runtime ([`Router::set_registry`]).
    registry: RwLock<Arc<Registry>>,
    state: Mutex<State>,
}

impl Router {
    pub fn new(registry: Arc<Registry>, config: RouterConfig) -> Self {
        Self {
            registry: RwLock::new(registry),
            state: Mutex::new(State {
                config,
                accounts: Vec::new(),
                round_robin: HashMap::new(),
                health: HashMap::new(),
                spend: Spend::default(),
                sticky: sticky::StickyCache::default(),
                free_excluded: Vec::new(),
            }),
        }
    }
    /// Current registry snapshot.
    pub fn registry(&self) -> Arc<Registry> {
        self.registry.read().clone()
    }
    /// Replace the provider catalog (e.g. after a custom provider file was added).
    /// Plans already in progress keep the snapshot they started with.
    pub fn set_registry(&self, registry: Arc<Registry>) {
        *self.registry.write() = registry;
    }
    pub fn config(&self) -> RouterConfig {
        self.state.lock().config.clone()
    }
    /// Replace the routing config. Session pins are dropped when the profiles,
    /// combos or model map change, so an edited route takes effect at once.
    pub fn set_config(&self, config: RouterConfig) {
        let mut st = self.state.lock();
        let routes_changed = st.config.profiles != config.profiles
            || st.config.combos != config.combos
            || st.config.model_map != config.model_map
            || st.config.default_profile != config.default_profile;
        if routes_changed || !config.sticky.enabled {
            st.sticky = sticky::StickyCache::default();
        }
        st.config = config;
    }
    /// Replace the account list. Health of accounts that still exist is kept.
    pub fn set_accounts(&self, accounts: Vec<AccountRef>) {
        let mut st = self.state.lock();
        let ids: HashSet<&str> = accounts.iter().map(|a| a.id.as_str()).collect();
        st.health.retain(|id, _| ids.contains(id.as_str()));
        st.sticky.retain_accounts(&ids);
        st.accounts = accounts;
    }

    /// Providers the built-in `hub/free` profile must skip, each with the reason shown in
    /// the route explanation (ADR-014: trial-only providers in server mode).
    pub fn set_free_exclusions(&self, excluded: Vec<(String, String)>) {
        self.state.lock().free_excluded = excluded;
    }

    /// Why `provider` is skipped in `hub/free`, if it is.
    pub fn free_exclusion(&self, provider: &str) -> Option<String> {
        self.state
            .lock()
            .free_excluded
            .iter()
            .find(|(p, _)| p == provider)
            .map(|(_, r)| r.clone())
    }

    /// Remember that `attempt` served `session` (call after a successful answer).
    pub fn stick(&self, session: &str, attempt: &Attempt, now: Instant) {
        let mut st = self.state.lock();
        if !st.config.sticky.enabled {
            return;
        }
        let cap = st.config.sticky.max_sessions;
        st.sticky.put(
            session,
            StickyTarget {
                provider: attempt.provider.clone(),
                model: attempt.model.clone(),
                account_id: attempt.account_id.clone(),
            },
            cap,
            now,
        );
    }

    /// The remembered target of `session`, if still live.
    pub fn sticky_target(&self, session: &str, now: Instant) -> Option<StickyTarget> {
        let mut st = self.state.lock();
        let ttl = st.config.sticky.ttl();
        st.sticky.get(session, ttl, now)
    }

    /// Name of the `decision` combo (ADR-017) that `model` resolves to, after the
    /// model map, if any. The server asks the decision model only for these.
    pub fn decision_combo(&self, model: &str) -> Option<String> {
        let st = self.state.lock();
        let cfg = &st.config;
        let mut name = model.trim().to_string();
        if let Some((_, target)) = cfg
            .model_map
            .iter()
            .filter(|(pat, _)| glob_match(pat, &name))
            .max_by_key(|(pat, _)| pat.len())
        {
            name = target.clone();
        }
        find_combo(&cfg.combos, &name)
            .filter(|c| c.strategy == ComboStrategy::Decision)
            .map(|c| c.name.clone())
    }

    /// Resolve `provider/model` (step c). Returns None when the provider is unknown or
    /// the model is neither listed nor allowed by an open catalog.
    fn resolve_provider_model(&self, s: &str) -> Option<(String, String)> {
        let (prov, model) = s.split_once('/')?;
        let registry = self.registry();
        let p = registry.get(prov)?;
        if model.is_empty() {
            return None;
        }
        match p.model(model) {
            Some(m) => Some((p.id.clone(), m.id.clone())),
            None if p.open_catalog => Some((p.id.clone(), model.to_string())),
            None => None,
        }
    }

    /// Steps (b)–(d). `None` means "not resolvable directly" (caller uses default profile).
    fn resolve_name(&self, cfg: &RouterConfig, name: &str) -> Result<Option<Resolved>, RouteError> {
        let lower = name.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix(PROFILE_PREFIX) {
            return match cfg
                .profiles
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(rest))
            {
                Some(p) => Ok(Some(Resolved::Profile(p.id.clone()))),
                None => Err(RouteError::UnknownModel(name.to_string())),
            };
        }
        if let Some(t) = self.resolve_provider_model(name) {
            return Ok(Some(Resolved::Direct(vec![t])));
        }
        let registry = self.registry();
        let found = registry.find_model(name);
        if !found.is_empty() {
            return Ok(Some(Resolved::Direct(
                found
                    .into_iter()
                    .map(|(p, m)| (p.id.clone(), m.id.clone()))
                    .collect(),
            )));
        }
        Ok(None)
    }

    fn profile_groups(cfg: &RouterConfig, id: &str) -> Result<Vec<Group>, RouteError> {
        let profile = cfg
            .profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| RouteError::UnknownModel(format!("{PROFILE_PREFIX}{id}")))?;
        Ok(profile
            .tiers
            .iter()
            .map(|t| Group {
                profile: Some(profile.id.clone()),
                tier: Some(t.name.clone()),
                budget: t.daily_budget_usd,
                targets: t
                    .targets
                    .iter()
                    .filter_map(|s| {
                        s.split_once('/')
                            .map(|(p, m)| (p.to_string(), m.to_string()))
                    })
                    .collect(),
            })
            .collect())
    }

    /// Ordered attempts for a request. Skips (with reasons) cooling-down accounts,
    /// exhausted budgets and models lacking required capabilities/context.
    pub fn plan(&self, req: &RouteRequest, now: Instant) -> Result<Vec<Attempt>, RouteError> {
        self.plan_or_cooling(req, now).map_err(|f| f.error)
    }

    /// Like [`Router::plan`], but on failure also returns the candidates that
    /// were skipped only because of a rate-limit/transient cooldown, so the
    /// caller can answer 429 with `Retry-After` or try the soonest one anyway.
    pub fn plan_or_cooling(
        &self,
        req: &RouteRequest,
        now: Instant,
    ) -> Result<Vec<Attempt>, PlanFailure> {
        let fail = |error: RouteError| PlanFailure {
            error,
            cooling: Vec::new(),
        };
        let mut st = self.state.lock();
        let cfg = st.config.clone();
        let mut notes: Vec<String> = Vec::new();

        // (a) model_map: the longest (most specific) matching pattern wins.
        let mut name = req.model.trim().to_string();
        if let Some((pat, target)) = cfg
            .model_map
            .iter()
            .filter(|(pat, _)| glob_match(pat, &name))
            .max_by_key(|(pat, _)| pat.len())
        {
            notes.push(format!("model_map '{pat}' → {target}"));
            name = target.clone();
        }

        // (a') combos (ADR-012): resolved like a one-tier profile.
        if let Some(combo) = find_combo(&cfg.combos, &name).cloned() {
            let registry = self.registry();
            let counter = st
                .round_robin
                .entry(format!("combo:{}", combo.name))
                .or_insert(0);
            let mut targets = combo::ordered_targets(&combo, &registry, counter);
            if let Some(allow) = req.allowed_models.as_ref().filter(|a| !a.is_empty()) {
                if !explicitly_granted(allow, &combo.name) {
                    let (ok, denied): (Vec<String>, Vec<String>) = targets
                        .into_iter()
                        .partition(|t| allow.iter().any(|g| allow_glob(g, t)));
                    if ok.is_empty() {
                        return Err(fail(RouteError::NotAllowed(format!(
                            "none of the targets of combo '{}' is allowed for this key",
                            combo.name
                        ))));
                    }
                    if !denied.is_empty() {
                        notes.push(format!("not allowed for this key: {}", denied.join(", ")));
                    }
                    targets = ok;
                }
            }
            if combo.strategy == ComboStrategy::Decision {
                let first = req.decision.as_ref().and_then(|d| d.class);
                match req.decision.as_ref().map(|d| d.note.as_str()) {
                    Some(n) if !n.is_empty() => notes.insert(0, n.to_string()),
                    _ => notes.insert(0, "decision: none; hard targets first".to_string()),
                }
                notes.push(format!("combo '{}' (decision)", combo.name));
                let groups: Vec<Group> =
                    combo::decision_split(&combo, first.unwrap_or(TargetClass::Hard))
                        .into_iter()
                        .map(|(class, list)| Group {
                            profile: Some(combo.name.clone()),
                            tier: Some(class.as_str().to_string()),
                            budget: None,
                            targets: list
                                .iter()
                                .filter(|t| targets.contains(t))
                                .filter_map(|s| {
                                    s.split_once('/')
                                        .map(|(p, m)| (p.to_string(), m.to_string()))
                                })
                                .collect(),
                        })
                        .filter(|g| !g.targets.is_empty())
                        .collect();
                return self.finish_plan(&mut st, req, &groups, &notes.join("; "), now);
            }
            notes.push(format!(
                "combo '{}' ({})",
                combo.name,
                combo.strategy.as_str()
            ));
            let groups = vec![Group {
                profile: Some(combo.name.clone()),
                tier: Some(combo.strategy.as_str().to_string()),
                budget: None,
                targets: targets
                    .iter()
                    .filter_map(|s| {
                        s.split_once('/')
                            .map(|(p, m)| (p.to_string(), m.to_string()))
                    })
                    .collect(),
            }];
            return self.finish_plan(&mut st, req, &groups, &notes.join("; "), now);
        }

        let resolved = self.resolve_name(&cfg, &name).map_err(fail)?;
        let default_groups = || Self::profile_groups(&cfg, &cfg.default_profile);
        let groups = match resolved {
            Some(Resolved::Profile(id)) => Self::profile_groups(&cfg, &id).map_err(fail)?,
            Some(Resolved::Direct(targets)) => {
                let has_account = targets
                    .iter()
                    .any(|(p, _)| st.accounts.iter().any(|a| a.enabled && &a.provider == p));
                if has_account {
                    vec![Group {
                        profile: None,
                        tier: None,
                        budget: None,
                        targets,
                    }]
                } else {
                    let list: Vec<String> =
                        targets.iter().map(|(p, m)| format!("{p}/{m}")).collect();
                    notes.push(format!(
                        "no enabled account for {}, using {PROFILE_PREFIX}{}",
                        list.join(", "),
                        cfg.default_profile
                    ));
                    default_groups().map_err(fail)?
                }
            }
            None => {
                notes.push(format!(
                    "'{}' not recognised, using {PROFILE_PREFIX}{}",
                    req.model, cfg.default_profile
                ));
                default_groups().map_err(fail)?
            }
        };

        self.finish_plan(&mut st, req, &groups, &notes.join("; "), now)
    }

    fn finish_plan(
        &self,
        st: &mut State,
        req: &RouteRequest,
        groups: &[Group],
        note: &str,
        now: Instant,
    ) -> Result<Vec<Attempt>, PlanFailure> {
        let mut cooling = Vec::new();
        let sticky = match req.session.as_deref() {
            Some(s) if st.config.sticky.enabled => {
                let ttl = st.config.sticky.ttl();
                st.sticky.get(s, ttl, now).map(|t| (s.to_string(), t))
            }
            _ => None,
        };
        // With a sticky target, plan every candidate so a healthy target late in the
        // list is not cut off by the attempt cap; the list is trimmed afterwards.
        let cap = if sticky.is_some() {
            usize::MAX
        } else {
            MAX_ATTEMPTS
        };
        match self.build_attempts(st, req, groups, note, now, &mut cooling, cap) {
            Ok(mut a) => {
                if let Some((session, target)) = sticky {
                    apply_sticky(&mut st.sticky, &session, &target, &mut a);
                }
                a.truncate(MAX_ATTEMPTS);
                Ok(a)
            }
            Err(error) => {
                if let Some((session, _)) = sticky {
                    st.sticky.remove(&session);
                }
                cooling.sort_by_key(|c| c.remaining);
                Err(PlanFailure { error, cooling })
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_attempts(
        &self,
        st: &mut State,
        req: &RouteRequest,
        groups: &[Group],
        note: &str,
        now: Instant,
        cooling: &mut Vec<CoolingCandidate>,
        cap: usize,
    ) -> Result<Vec<Attempt>, RouteError> {
        let registry = self.registry();
        let mut attempts: Vec<Attempt> = Vec::new();
        let mut skipped_since_last: Vec<String> = Vec::new();
        let mut all_skips: Vec<String> = Vec::new();
        let mut seen: HashSet<(String, String)> = HashSet::new();
        let mut rotated: HashMap<String, Vec<AccountRef>> = HashMap::new();
        // NoAccounts only when no target provider has any enabled account at all.
        let any_account = groups
            .iter()
            .flat_map(|g| g.targets.iter())
            .any(|(prov, _)| st.accounts.iter().any(|a| a.enabled && &a.provider == prov));

        let mut skip = |msg: String, since: &mut Vec<String>| {
            all_skips.push(msg.clone());
            since.push(msg);
        };

        'groups: for g in groups {
            let label = match (&g.profile, &g.tier) {
                (Some(p), Some(t)) => format!("{p}/{t}"),
                _ => "direct".to_string(),
            };
            if let (Some(p), Some(t), Some(budget)) = (&g.profile, &g.tier, g.budget) {
                let key = (p.clone(), t.clone());
                let spent = st.spend.by_tier.get(&key).copied().unwrap_or(0.0);
                let reserved = st.spend.reserved.get(&key).copied().unwrap_or(0.0);
                if spent + reserved >= budget {
                    skip(
                        budget_exhausted_msg(&label, budget, spent, reserved),
                        &mut skipped_since_last,
                    );
                    continue;
                }
            }
            for (idx, (prov_id, model_id)) in g.targets.iter().enumerate() {
                let target = format!("{prov_id}/{model_id}");
                let Some(provider) = registry.get(prov_id) else {
                    skip(
                        format!("{target}: unknown provider"),
                        &mut skipped_since_last,
                    );
                    continue;
                };
                let info = provider.model(model_id);
                if info.is_none() && !provider.open_catalog {
                    skip(
                        format!("{target}: model not in catalog"),
                        &mut skipped_since_last,
                    );
                    continue;
                }
                if g.profile.as_deref() == Some(FREE_PROFILE) {
                    if let Some((_, why)) = st.free_excluded.iter().find(|(p, _)| p == prov_id) {
                        skip(format!("{target}: {why}"), &mut skipped_since_last);
                        continue;
                    }
                }
                if provider.is_bridge() && !req.local {
                    // ADR-009: subscriptions are personal; never through tunnels, remote peers
                    // or hub-issued keys (`local` is set only for the owner's local proxy key).
                    skip(
                        format!("{target}: subscription bridges are local-only"),
                        &mut skipped_since_last,
                    );
                    continue;
                }
                let model = info
                    .map(|m| m.id.clone())
                    .unwrap_or_else(|| model_id.clone());
                if let Some(m) = info {
                    // Bridges never get client tools; the server applies the bridge's
                    // tools policy (skip / ignore) per attempt.
                    if req.needs_tools && !m.has(Capability::Tools) && !provider.is_bridge() {
                        skip(
                            format!("{target} lacks tool support"),
                            &mut skipped_since_last,
                        );
                        continue;
                    }
                    if req.needs_vision && !m.has(Capability::Vision) {
                        skip(format!("{target} lacks vision"), &mut skipped_since_last);
                        continue;
                    }
                    if req.approx_input_tokens as f64 > m.context as f64 * CONTEXT_HEADROOM {
                        skip(
                            format!(
                                "{target} context {} too small for ~{} tokens",
                                m.context, req.approx_input_tokens
                            ),
                            &mut skipped_since_last,
                        );
                        continue;
                    }
                }

                // Rotate this provider's accounts once per plan (round-robin).
                if !rotated.contains_key(prov_id) {
                    let mut accts: Vec<AccountRef> = st
                        .accounts
                        .iter()
                        .filter(|a| a.enabled && &a.provider == prov_id)
                        .cloned()
                        .collect();
                    if !accts.is_empty() {
                        let counter = st.round_robin.entry(prov_id.clone()).or_insert(0);
                        let start = (*counter % accts.len() as u64) as usize;
                        *counter = counter.wrapping_add(1);
                        accts.rotate_left(start);
                    }
                    rotated.insert(prov_id.clone(), accts);
                }
                let mut accts = rotated.get(prov_id).cloned().unwrap_or_default();
                // ADR-011: accounts close to a known quota limit go last (stable sort).
                accts.sort_by_key(|a| {
                    st.health
                        .get(&a.id)
                        .and_then(|h| h.quota_pressure(Some(&model), now))
                        .is_some_and(|(u, _, _)| u >= QUOTA_DEPRIORITIZE_AT)
                });
                if accts.is_empty() {
                    skip(
                        format!("{target}: no enabled {prov_id} account"),
                        &mut skipped_since_last,
                    );
                    continue;
                }

                for acct in &accts {
                    if !seen.insert((acct.id.clone(), model.clone())) {
                        continue;
                    }
                    if let Some(h) = st.health.get(&acct.id) {
                        let q = h.quota_remaining(now);
                        if !q.is_zero() {
                            let detail = h
                                .manual
                                .as_ref()
                                .map(|(m, _)| format!(" ({})", m.detail))
                                .unwrap_or_default();
                            skip(
                                format!(
                                    "{prov_id} key '{}' quota exhausted{detail}, resets in {}s",
                                    acct.label,
                                    ceil_secs(q)
                                ),
                                &mut skipped_since_last,
                            );
                            continue;
                        }
                        let acc = h.account_remaining(now);
                        if !acc.is_zero() {
                            skip(
                                format!(
                                    "{prov_id} key '{}' cooling down {}s",
                                    acct.label,
                                    ceil_secs(acc)
                                ),
                                &mut skipped_since_last,
                            );
                            continue;
                        }
                        let m = h.model_remaining(&model, now);
                        if !m.is_zero() {
                            cooling.push(CoolingCandidate {
                                attempt: Attempt {
                                    provider: prov_id.clone(),
                                    model: model.clone(),
                                    account_id: acct.id.clone(),
                                    profile: g.profile.clone(),
                                    tier: g.tier.clone(),
                                    reason: format!(
                                        "{label} #{}: {prov_id}/{model} via '{}' (cooling down {}s; \
                                         tried anyway, nothing else is available)",
                                        idx + 1,
                                        acct.label,
                                        ceil_secs(m)
                                    ),
                                },
                                remaining: m,
                                class: h
                                    .model_class
                                    .get(&model)
                                    .copied()
                                    .unwrap_or(ErrorClass::Transient),
                            });
                            skip(
                                format!(
                                    "{prov_id} key '{}' cooling down {}s for {model}",
                                    acct.label,
                                    ceil_secs(m)
                                ),
                                &mut skipped_since_last,
                            );
                            continue;
                        }
                    }
                    let mut reason = String::new();
                    if !note.is_empty() {
                        reason.push_str(note);
                        reason.push_str("; ");
                    }
                    reason.push_str(&format!(
                        "{label} #{}: {prov_id}/{model} via '{}'",
                        idx + 1,
                        acct.label
                    ));
                    if !skipped_since_last.is_empty() {
                        reason.push_str(&format!(" (skipped: {})", skipped_since_last.join(", ")));
                        skipped_since_last.clear();
                    }
                    attempts.push(Attempt {
                        provider: prov_id.clone(),
                        model: model.clone(),
                        account_id: acct.id.clone(),
                        profile: g.profile.clone(),
                        tier: g.tier.clone(),
                        reason,
                    });
                    if attempts.len() >= cap {
                        break 'groups;
                    }
                }
            }
        }

        if !attempts.is_empty() {
            return Ok(attempts);
        }
        if !any_account {
            return Err(RouteError::NoAccounts(req.model.clone()));
        }
        Err(RouteError::AllUnavailable(all_skips))
    }

    /// Feed back the result of an attempt.
    pub fn report(&self, attempt: &Attempt, outcome: &Outcome, now: Instant) {
        let mut st = self.state.lock();
        let h = st.health.entry(attempt.account_id.clone()).or_default();
        let model = attempt.model.clone();
        match outcome {
            Outcome::Success { latency_ms } => {
                h.successes += 1;
                let l = *latency_ms as f64;
                h.ewma = Some(match h.ewma {
                    Some(prev) => EWMA_ALPHA * l + (1.0 - EWMA_ALPHA) * prev,
                    None => l,
                });
                h.rate_streak.remove(&model);
                h.transient_streak.remove(&model);
                h.model_class.remove(&model);
                h.model_until.remove(&model);
                h.account_until = None;
                // A success can still report an empty window (this request used the last
                // slot): keep the account+model parked until the reported reset.
                if let Some(until) = h.header_exhausted_until(&model, now) {
                    h.model_class.insert(model.clone(), ErrorClass::RateLimit);
                    h.model_until.insert(model, until);
                }
            }
            Outcome::Failure {
                class,
                retry_after,
                message,
            } => {
                h.failures += 1;
                h.last_error = Some(truncate_chars(message, LAST_ERROR_MAX_CHARS));
                match class {
                    ErrorClass::RateLimit => {
                        let n = h.rate_streak.entry(model.clone()).or_insert(0);
                        *n = n.saturating_add(1);
                        let delay = match retry_after {
                            Some(d) => (*d).min(RETRY_AFTER_CAP),
                            None => backoff(RATE_LIMIT_BASE, *n, RATE_LIMIT_CAP),
                        };
                        h.model_class.insert(model.clone(), ErrorClass::RateLimit);
                        h.model_until.insert(model, now + delay);
                    }
                    ErrorClass::Transient => {
                        let n = h.transient_streak.entry(model.clone()).or_insert(0);
                        *n = n.saturating_add(1);
                        let mut delay = backoff(TRANSIENT_BASE, *n, TRANSIENT_CAP);
                        if let Some(d) = retry_after {
                            delay = delay.max((*d).min(RETRY_AFTER_CAP));
                        }
                        h.model_class.insert(model.clone(), ErrorClass::Transient);
                        h.model_until.insert(model, now + delay);
                    }
                    ErrorClass::Credential => {
                        let lower = message.to_ascii_lowercase();
                        let delay = if lower.contains("402") || contains_any(&lower, QUOTA_PHRASES)
                        {
                            QUOTA_COOLDOWN
                        } else {
                            CREDENTIAL_COOLDOWN
                        };
                        h.account_until = Some(now + delay);
                    }
                    ErrorClass::ContextOverflow | ErrorClass::Request => {}
                }
            }
        }
    }

    /// Estimated cost of one request: `input_tokens` plus an output allowance of
    /// [`OUTPUT_ALLOWANCE_TOKENS`] capped by `max_tokens`. Unknown models cost 0.
    pub fn estimate_cost(
        &self,
        provider: &str,
        model: &str,
        input_tokens: u64,
        max_tokens: Option<u32>,
    ) -> f64 {
        let output = max_tokens
            .map(u64::from)
            .unwrap_or(OUTPUT_ALLOWANCE_TOKENS)
            .min(OUTPUT_ALLOWANCE_TOKENS);
        self.registry().cost(
            provider,
            model,
            &hub_ir::Usage {
                input_tokens,
                output_tokens: output,
                ..Default::default()
            },
        )
    }

    /// Reserve `est_usd` against the attempt's profile-tier daily budget before
    /// dispatching it, so concurrent requests cannot all pass the budget check and
    /// overshoot together. `Err` (with a route-reason message) when spend plus
    /// in-flight reservations already reach the budget.
    ///
    /// Overshoot is bounded: a tier admits requests only while
    /// `spent + reserved < budget`, so the excess is at most one request's cost
    /// plus estimation error. Settle with [`BudgetReservation::settle`]; dropping the
    /// reservation (failed attempt, client gone) releases it.
    pub fn reserve(
        self: &Arc<Self>,
        attempt: &Attempt,
        est_usd: f64,
        day: &str,
    ) -> Result<BudgetReservation, String> {
        let mut res = BudgetReservation {
            router: self.clone(),
            key: None,
            usd: 0.0,
            day: day.to_string(),
            done: false,
        };
        let (Some(p), Some(t)) = (&attempt.profile, &attempt.tier) else {
            return Ok(res);
        };
        let key = (p.clone(), t.clone());
        let mut st = self.state.lock();
        roll_day(&mut st.spend, day);
        let budget = st
            .config
            .profiles
            .iter()
            .find(|pr| &pr.id == p)
            .and_then(|pr| pr.tiers.iter().find(|tr| &tr.name == t))
            .and_then(|tr| tr.daily_budget_usd);
        if let Some(budget) = budget {
            let spent = st.spend.by_tier.get(&key).copied().unwrap_or(0.0);
            let reserved = st.spend.reserved.get(&key).copied().unwrap_or(0.0);
            if spent + reserved >= budget {
                res.done = true;
                return Err(budget_exhausted_msg(
                    &format!("{p}/{t}"),
                    budget,
                    spent,
                    reserved,
                ));
            }
            let est = if est_usd.is_finite() && est_usd > 0.0 {
                est_usd
            } else {
                0.0
            };
            *st.spend.reserved.entry(key.clone()).or_insert(0.0) += est;
            res.usd = est;
        }
        res.key = Some(key);
        Ok(res)
    }

    fn unreserve(st: &mut State, key: &(String, String), usd: f64, day: &str) {
        // A day rollover already cleared every reservation.
        if usd <= 0.0 || st.spend.day != day {
            return;
        }
        if let Some(r) = st.spend.reserved.get_mut(key) {
            *r -= usd;
            if *r <= 1e-12 {
                st.spend.reserved.remove(key);
            }
        }
    }

    /// Cost currently reserved by in-flight requests for a profile tier.
    pub fn tier_reserved(&self, profile: &str, tier: &str) -> f64 {
        self.state
            .lock()
            .spend
            .reserved
            .get(&(profile.to_string(), tier.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    /// Record spend against the attempt's profile tier for `day` (YYYY-MM-DD).
    /// A new `day` resets all tier spend counters.
    pub fn record_spend(&self, attempt: &Attempt, usd: f64, day: &str) {
        let mut st = self.state.lock();
        roll_day(&mut st.spend, day);
        if let (Some(p), Some(t)) = (&attempt.profile, &attempt.tier) {
            if usd.is_finite() && usd > 0.0 {
                *st.spend
                    .by_tier
                    .entry((p.clone(), t.clone()))
                    .or_insert(0.0) += usd;
            }
        }
    }

    /// Tell the router the current day (YYYY-MM-DD) without recording spend, so tier
    /// budgets reset at midnight even if no request has been billed yet today.
    pub fn roll_day(&self, day: &str) {
        roll_day(&mut self.state.lock().spend, day);
    }

    /// Spend recorded today for a profile tier.
    pub fn tier_spend(&self, profile: &str, tier: &str) -> f64 {
        self.state
            .lock()
            .spend
            .by_tier
            .get(&(profile.to_string(), tier.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    /// Record the rate-limit windows a provider reported for `account_id` + `model`
    /// (ADR-011). A window at zero with a pending reset parks the account+model in the
    /// regular rate-limit cooldown until that reset (capped at 25 h).
    pub fn observe_rate_limits(
        &self,
        account_id: &str,
        model: &str,
        windows: &[RateWindow],
        now: Instant,
    ) {
        if windows.is_empty() {
            return;
        }
        let mut st = self.state.lock();
        if !st.accounts.iter().any(|a| a.id == account_id) {
            return;
        }
        let h = st.health.entry(account_id.to_string()).or_default();
        let stored = windows
            .iter()
            .map(|w| StoredWindow {
                name: w.name.clone(),
                limit: w.limit,
                remaining: w.remaining,
                reset_at: w.reset_after.map(|d| now + d.min(QUOTA_RESET_CAP)),
            })
            .collect();
        h.windows.insert(
            model.to_string(),
            ModelWindows {
                observed: now,
                windows: stored,
            },
        );
        if let Some(until) = h.header_exhausted_until(model, now) {
            let cur = h.model_until.get(model).copied();
            if cur.is_none_or(|c| c < until) {
                h.model_until.insert(model.to_string(), until);
                h.model_class
                    .insert(model.to_string(), ErrorClass::RateLimit);
            }
        }
    }

    /// Set (or clear with `None`) the manual quota state of an account (ADR-011).
    /// An exhausted quota blocks the whole account until it resets.
    pub fn set_manual_quota(&self, account_id: &str, q: Option<ManualQuota>, now: Instant) {
        let mut st = self.state.lock();
        if q.is_none() && !st.health.contains_key(account_id) {
            return;
        }
        let h = st.health.entry(account_id.to_string()).or_default();
        h.quota_until = q
            .as_ref()
            .filter(|q| q.exhausted)
            .map(|q| now + q.resets_in.min(Duration::from_secs(40 * 86_400)));
        h.manual = q.map(|q| (q, now));
    }

    /// Quota state of every configured account.
    pub fn quota_snapshot(&self, now: Instant) -> Vec<AccountQuotaSnapshot> {
        let st = self.state.lock();
        st.accounts
            .iter()
            .map(|a| {
                let h = st.health.get(&a.id);
                let mut windows = Vec::new();
                let mut manual = (None, None, None);
                let mut exhausted = false;
                if let Some(h) = h {
                    for (model, mw) in &h.windows {
                        for w in &mw.windows {
                            let (remaining, used, reset) = w.current(now);
                            windows.push(WindowSnapshot {
                                model: model.clone(),
                                name: w.name.clone(),
                                limit: w.limit,
                                remaining,
                                used_pct: used.map(|u| (u * 1000.0).round() / 10.0),
                                reset_in_ms: reset.map(dur_ms),
                                observed_ago_ms: dur_ms(now.saturating_duration_since(mw.observed)),
                            });
                        }
                        if h.header_exhausted_until(model, now).is_some() {
                            exhausted = true;
                        }
                    }
                    if let Some((mq, at)) = &h.manual {
                        let left = mq
                            .resets_in
                            .saturating_sub(now.saturating_duration_since(*at));
                        manual = (
                            Some((mq.used_fraction * 1000.0).round() / 10.0),
                            Some(dur_ms(left)),
                            Some(mq.detail.clone()),
                        );
                    }
                    if !h.quota_remaining(now).is_zero() {
                        exhausted = true;
                    }
                }
                windows.sort_by(|x, y| x.model.cmp(&y.model).then(x.name.cmp(&y.name)));
                AccountQuotaSnapshot {
                    account_id: a.id.clone(),
                    provider: a.provider.clone(),
                    windows,
                    manual_used_pct: manual.0,
                    manual_reset_in_ms: manual.1,
                    manual_detail: manual.2,
                    exhausted,
                }
            })
            .collect()
    }

    pub fn health_snapshot(&self, now: Instant) -> Vec<AccountHealth> {
        let st = self.state.lock();
        st.accounts
            .iter()
            .map(|a| {
                let h = st.health.get(&a.id);
                let cooldown = h.map(|h| h.max_remaining(now)).unwrap_or_default();
                let quota = h.and_then(|h| h.quota_pressure(None, now));
                let state = if !a.enabled {
                    "disabled"
                } else if h.is_some_and(|h| !h.quota_remaining(now).is_zero()) {
                    "exhausted"
                } else if !cooldown.is_zero() {
                    "cooldown"
                } else {
                    "ok"
                };
                AccountHealth {
                    account_id: a.id.clone(),
                    provider: a.provider.clone(),
                    state: state.to_string(),
                    cooldown_ms: u64::try_from(cooldown.as_millis()).unwrap_or(u64::MAX),
                    last_error: h.and_then(|h| h.last_error.clone()),
                    latency_ms_ewma: h.and_then(|h| h.ewma),
                    successes: h.map(|h| h.successes).unwrap_or(0),
                    failures: h.map(|h| h.failures).unwrap_or(0),
                    quota_used_pct: quota.map(|(u, _, _)| (u * 1000.0).round() / 10.0),
                    quota_reset_ms: quota.and_then(|(_, r, _)| r).map(dur_ms),
                    quota_source: quota.map(|(_, _, s)| s.to_string()),
                }
            })
            .collect()
    }
}

/// Move the remembered target to the front, or drop the session when it is no
/// longer a usable candidate (cooling down, exhausted, over budget, not allowed…).
fn apply_sticky(
    cache: &mut sticky::StickyCache,
    session: &str,
    target: &StickyTarget,
    attempts: &mut Vec<Attempt>,
) {
    let pos = attempts.iter().position(|a| {
        a.account_id == target.account_id
            && a.model == target.model
            && a.provider == target.provider
    });
    match pos {
        Some(i) => {
            let mut a = attempts.remove(i);
            a.reason = format!(
                "sticky: same account+model as this session's previous turn (keeps the prompt \
                 cache); {}",
                a.reason
            );
            attempts.insert(0, a);
        }
        None => {
            cache.remove(session);
            if let Some(first) = attempts.first_mut() {
                first.reason = format!(
                    "sticky target {}/{} unavailable; routed normally; {}",
                    target.provider, target.model, first.reason
                );
            }
        }
    }
}

fn dur_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn roll_day(spend: &mut Spend, day: &str) {
    if spend.day != day {
        spend.day = day.to_string();
        spend.by_tier.clear();
        spend.reserved.clear();
    }
}

fn budget_exhausted_msg(label: &str, budget: f64, spent: f64, reserved: f64) -> String {
    if reserved > 0.0 {
        format!(
            "{label} daily budget ${budget:.2} exhausted (${spent:.2} spent, \
             ${reserved:.2} reserved by in-flight requests)"
        )
    } else {
        format!("{label} daily budget ${budget:.2} exhausted (${spent:.2} spent)")
    }
}

/// Output tokens assumed for a budget reservation when `max_tokens` is larger or unset.
pub const OUTPUT_ALLOWANCE_TOKENS: u64 = 1024;

/// An in-flight cost reservation against a profile tier's daily budget
/// ([`Router::reserve`]). Dropping it without [`BudgetReservation::settle`] releases it.
pub struct BudgetReservation {
    router: Arc<Router>,
    /// `(profile, tier)`; None for direct (non-profile) attempts.
    key: Option<(String, String)>,
    usd: f64,
    day: String,
    done: bool,
}

impl std::fmt::Debug for BudgetReservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BudgetReservation")
            .field("key", &self.key)
            .field("usd", &self.usd)
            .field("day", &self.day)
            .finish()
    }
}

impl BudgetReservation {
    /// Estimated cost held by this reservation (0 for unbudgeted tiers).
    pub fn reserved_usd(&self) -> f64 {
        self.usd
    }

    /// Replace the estimate with the actual cost, recorded for `day`.
    pub fn settle(mut self, actual_usd: f64, day: &str) {
        self.done = true;
        let mut st = self.router.state.lock();
        if let Some(key) = &self.key {
            Router::unreserve(&mut st, key, self.usd, &self.day);
        }
        roll_day(&mut st.spend, day);
        if let Some(key) = &self.key {
            if actual_usd.is_finite() && actual_usd > 0.0 {
                *st.spend.by_tier.entry(key.clone()).or_insert(0.0) += actual_usd;
            }
        }
    }
}

impl Drop for BudgetReservation {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        if let Some(key) = &self.key {
            let mut st = self.router.state.lock();
            Router::unreserve(&mut st, key, self.usd, &self.day);
        }
    }
}

/// `base · 2^(n-1)`, capped.
fn backoff(base: Duration, n: u32, cap: Duration) -> Duration {
    let exp = n.saturating_sub(1).min(20);
    base.saturating_mul(1u32 << exp).min(cap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_ir::WireFormat;
    use hub_registry::{AuthKind, ModelInfo, Provider};
    use pretty_assertions::assert_eq;

    const _: () = {
        const fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Router>();
    };

    fn model(id: &str, context: u64, caps: &[Capability]) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            name: None,
            context,
            max_output: None,
            input_per_mtok: 1.0,
            output_per_mtok: 2.0,
            cache_read_per_mtok: None,
            cache_write_per_mtok: None,
            caps: caps.to_vec(),
            aliases: vec![],
            history_immutable: false,
        }
    }

    fn provider(id: &str, open: bool, models: Vec<ModelInfo>) -> Provider {
        Provider {
            id: id.into(),
            name: id.to_uppercase(),
            wire: WireFormat::OpenaiChat,
            base_url: format!("https://{id}.test"),
            auth: AuthKind::Bearer,
            headers: BTreeMap::new(),
            docs: None,
            key_url: None,
            signup_url: None,
            path: None,
            tier: "paid".into(),
            open_catalog: open,
            models,
            kind: hub_registry::ProviderKind::Http,
            bridge: None,
            free_tier: None,
        }
    }

    const ALL: &[Capability] = &[Capability::Tools, Capability::Vision, Capability::Streaming];

    fn registry() -> Arc<Registry> {
        let mut r = Registry::default();
        let mut big = model("alpha-big", 1000, ALL);
        big.aliases = vec!["alpha-big-20261201".into()];
        r.insert(provider(
            "alpha",
            false,
            vec![big, model("alpha-small", 100, &[Capability::Streaming])],
        ));
        r.insert(provider(
            "beta",
            false,
            vec![model("beta-mid", 1000, ALL), model("shared", 1000, ALL)],
        ));
        r.insert(provider("gamma", false, vec![model("shared", 1000, ALL)]));
        r.insert(provider(
            "orx",
            true,
            vec![model("vendor/listed", 1000, &[Capability::Streaming])],
        ));
        Arc::new(r)
    }

    fn profiles() -> Vec<Profile> {
        vec![
            Profile {
                id: "main".into(),
                description: String::new(),
                tiers: vec![
                    Tier {
                        name: "primary".into(),
                        targets: vec!["alpha/alpha-big".into()],
                        daily_budget_usd: Some(1.0),
                    },
                    Tier {
                        name: "cheap".into(),
                        targets: vec!["beta/beta-mid".into()],
                        daily_budget_usd: None,
                    },
                ],
            },
            Profile {
                id: "small".into(),
                description: String::new(),
                tiers: vec![Tier {
                    name: "only".into(),
                    targets: vec!["alpha/alpha-small".into()],
                    daily_budget_usd: None,
                }],
            },
        ]
    }

    fn acct(id: &str, provider: &str, label: &str) -> AccountRef {
        AccountRef {
            id: id.into(),
            provider: provider.into(),
            label: label.into(),
            enabled: true,
        }
    }

    fn router() -> Router {
        let r = Router::new(
            registry(),
            RouterConfig {
                profiles: profiles(),
                default_profile: "main".into(),
                model_map: BTreeMap::new(),
                combos: Vec::new(),
                ..Default::default()
            },
        );
        r.set_accounts(vec![
            acct("a1", "alpha", "Work"),
            acct("a2", "alpha", "Personal"),
            acct("b1", "beta", "Beta key"),
            acct("o1", "orx", "OR key"),
        ]);
        r
    }

    fn req(model: &str) -> RouteRequest {
        RouteRequest {
            model: model.into(),
            ..Default::default()
        }
    }

    fn ids(attempts: &[Attempt]) -> Vec<String> {
        attempts
            .iter()
            .map(|a| format!("{}:{}/{}", a.account_id, a.provider, a.model))
            .collect()
    }

    fn fail(class: ErrorClass, retry_after: Option<Duration>) -> Outcome {
        Outcome::Failure {
            class,
            retry_after,
            message: "boom".into(),
        }
    }

    #[test]
    fn round_robin_across_two_accounts() {
        let r = router();
        let now = Instant::now();
        let p1 = r.plan(&req("hub/main"), now).expect("plan");
        let p2 = r.plan(&req("hub/main"), now).expect("plan");
        let p3 = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(
            ids(&p1),
            vec![
                "a1:alpha/alpha-big",
                "a2:alpha/alpha-big",
                "b1:beta/beta-mid"
            ]
        );
        assert_eq!(
            ids(&p2),
            vec![
                "a2:alpha/alpha-big",
                "a1:alpha/alpha-big",
                "b1:beta/beta-mid"
            ]
        );
        assert_eq!(ids(&p3), ids(&p1));
        assert_eq!(p1[0].profile.as_deref(), Some("main"));
        assert_eq!(p1[0].tier.as_deref(), Some("primary"));
        assert_eq!(p1[0].reason, "main/primary #1: alpha/alpha-big via 'Work'");
        assert_eq!(p1[2].tier.as_deref(), Some("cheap"));
    }

    #[test]
    fn rate_limit_falls_back_to_next_account_then_next_tier() {
        let r = router();
        let now = Instant::now();
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        r.report(&plan[0], &fail(ErrorClass::RateLimit, None), now);
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(ids(&plan), vec!["a2:alpha/alpha-big", "b1:beta/beta-mid"]);
        r.report(&plan[0], &fail(ErrorClass::RateLimit, None), now);
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(ids(&plan), vec!["b1:beta/beta-mid"]);
        assert!(
            plan[0]
                .reason
                .starts_with("main/cheap #1: beta/beta-mid via 'Beta key' (skipped: "),
            "{}",
            plan[0].reason
        );
        assert!(
            plan[0]
                .reason
                .contains("alpha key 'Work' cooling down 2s for alpha-big"),
            "{}",
            plan[0].reason
        );
        // Exponential backoff: second 429 on a1 → 4s.
        let a1 = Attempt {
            account_id: "a1".into(),
            ..plan[0].clone()
        };
        let a1 = Attempt {
            provider: "alpha".into(),
            model: "alpha-big".into(),
            ..a1
        };
        r.report(&a1, &fail(ErrorClass::RateLimit, None), now);
        let h = r.health_snapshot(now);
        let a1h = h.iter().find(|h| h.account_id == "a1").expect("a1");
        assert_eq!(a1h.cooldown_ms, 4000);
        assert_eq!(a1h.state, "cooldown");
        // Cooldowns expire.
        let later = now + Duration::from_secs(5);
        assert_eq!(r.plan(&req("hub/main"), later).expect("plan").len(), 3);
    }

    #[test]
    fn rate_limit_backoff_is_capped() {
        let r = router();
        let now = Instant::now();
        let a = Attempt {
            provider: "alpha".into(),
            model: "alpha-big".into(),
            account_id: "a1".into(),
            profile: None,
            tier: None,
            reason: String::new(),
        };
        for _ in 0..20 {
            r.report(&a, &fail(ErrorClass::RateLimit, None), now);
        }
        let h = r.health_snapshot(now);
        assert_eq!(
            h.iter()
                .find(|h| h.account_id == "a1")
                .map(|h| h.cooldown_ms),
            Some(240_000)
        );
    }

    #[test]
    fn retry_after_is_respected() {
        let r = router();
        let now = Instant::now();
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        r.report(
            &plan[0],
            &fail(ErrorClass::RateLimit, Some(Duration::from_secs(41))),
            now,
        );
        let h = r.health_snapshot(now);
        assert_eq!(
            h.iter()
                .find(|h| h.account_id == "a1")
                .map(|h| h.cooldown_ms),
            Some(41_000)
        );
        let at40 = r
            .plan(&req("hub/main"), now + Duration::from_secs(40))
            .expect("plan");
        assert!(at40
            .iter()
            .all(|a| a.account_id != "a1" || a.model != "alpha-big"));
        let at41 = r
            .plan(&req("hub/main"), now + Duration::from_secs(41))
            .expect("plan");
        assert!(at41.iter().any(|a| a.account_id == "a1"));
    }

    #[test]
    fn credential_cooldown_blocks_whole_account() {
        let r = router();
        let now = Instant::now();
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        r.report(&plan[0], &fail(ErrorClass::Credential, None), now);
        // a1 is out for every model, including alpha-small.
        let p = r.plan(&req("alpha/alpha-small"), now).expect("plan");
        assert_eq!(ids(&p), vec!["a2:alpha/alpha-small"]);
        let h = r.health_snapshot(now);
        let a1 = h.iter().find(|h| h.account_id == "a1").expect("a1");
        assert_eq!(a1.cooldown_ms, 600_000);
        assert_eq!(a1.last_error.as_deref(), Some("boom"));
        assert_eq!(a1.failures, 1);
        // Quota exhaustion → 1 hour.
        let a2 = Attempt {
            account_id: "a2".into(),
            ..plan[0].clone()
        };
        r.report(
            &a2,
            &Outcome::Failure {
                class: ErrorClass::Credential,
                retry_after: None,
                message: "402 insufficient_quota".into(),
            },
            now,
        );
        let h = r.health_snapshot(now);
        assert_eq!(
            h.iter()
                .find(|h| h.account_id == "a2")
                .map(|h| h.cooldown_ms),
            Some(3_600_000)
        );
        // Both alpha keys out → fall through to beta with reasons.
        let p = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(ids(&p), vec!["b1:beta/beta-mid"]);
        assert!(
            p[0].reason.contains("alpha key 'Work' cooling down 600s"),
            "{}",
            p[0].reason
        );
    }

    #[test]
    fn transient_cooldown_doubles_and_caps() {
        let r = router();
        let now = Instant::now();
        let a = Attempt {
            provider: "alpha".into(),
            model: "alpha-big".into(),
            account_id: "a1".into(),
            profile: None,
            tier: None,
            reason: String::new(),
        };
        let cd = |r: &Router| {
            r.health_snapshot(now)
                .into_iter()
                .find(|h| h.account_id == "a1")
                .map(|h| h.cooldown_ms)
        };
        r.report(&a, &fail(ErrorClass::Transient, None), now);
        assert_eq!(cd(&r), Some(5_000));
        r.report(&a, &fail(ErrorClass::Transient, None), now);
        assert_eq!(cd(&r), Some(10_000));
        for _ in 0..10 {
            r.report(&a, &fail(ErrorClass::Transient, None), now);
        }
        assert_eq!(cd(&r), Some(60_000));
        // Success resets and records latency.
        r.report(&a, &Outcome::Success { latency_ms: 100 }, now);
        r.report(&a, &Outcome::Success { latency_ms: 200 }, now);
        let h = r
            .health_snapshot(now)
            .into_iter()
            .find(|h| h.account_id == "a1")
            .expect("a1");
        assert_eq!(h.cooldown_ms, 0);
        assert_eq!(h.state, "ok");
        assert_eq!(h.successes, 2);
        assert_eq!(h.failures, 12);
        assert!((h.latency_ms_ewma.expect("ewma") - 130.0).abs() < 1e-9);
        r.report(&a, &fail(ErrorClass::Transient, None), now);
        assert_eq!(cd(&r), Some(5_000));
    }

    #[test]
    fn plan_or_cooling_reports_soonest_cooldown_and_reason() {
        let r = router();
        let now = Instant::now();
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(plan.len(), 3);
        for (i, a) in plan.iter().enumerate() {
            let d = Duration::from_secs(10 - i as u64);
            r.report(a, &fail(ErrorClass::RateLimit, Some(d)), now);
        }
        let f = r
            .plan_or_cooling(&req("hub/main"), now)
            .expect_err("all cooling");
        assert!(matches!(f.error, RouteError::AllUnavailable(_)));
        assert_eq!(f.cooling.len(), 3);
        assert_eq!(f.cooling[0].remaining, Duration::from_secs(8));
        assert_eq!(f.cooling[0].attempt.account_id, plan[2].account_id);
        assert!(f.cooling.iter().all(|c| c.class == ErrorClass::RateLimit));
        assert!(f.cooling[0].attempt.reason.contains("tried anyway"));
        // A transient failure changes the recorded reason.
        r.report(&plan[0], &fail(ErrorClass::Transient, None), now);
        let f = r
            .plan_or_cooling(&req("hub/main"), now)
            .expect_err("all cooling");
        let c0 = f
            .cooling
            .iter()
            .find(|c| c.attempt.account_id == plan[0].account_id)
            .expect("a1");
        assert_eq!(c0.class, ErrorClass::Transient);
        // Success clears it; a plan is possible again.
        r.report(&plan[0], &Outcome::Success { latency_ms: 1 }, now);
        assert!(r.plan_or_cooling(&req("hub/main"), now).is_ok());
        // Credential cooldowns are never offered.
        let r = router();
        for a in &plan {
            r.report(a, &fail(ErrorClass::Credential, None), now);
        }
        let f = r
            .plan_or_cooling(&req("hub/main"), now)
            .expect_err("all cooling");
        assert!(f.cooling.is_empty());
    }

    #[test]
    fn request_and_overflow_errors_do_not_cool_down() {
        let r = router();
        let now = Instant::now();
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        let long = "x".repeat(1000);
        r.report(
            &plan[0],
            &Outcome::Failure {
                class: ErrorClass::Request,
                retry_after: None,
                message: long,
            },
            now,
        );
        r.report(&plan[0], &fail(ErrorClass::ContextOverflow, None), now);
        let h = r
            .health_snapshot(now)
            .into_iter()
            .find(|h| h.account_id == "a1")
            .expect("a1");
        assert_eq!(h.cooldown_ms, 0);
        assert_eq!(h.state, "ok");
        assert_eq!(h.failures, 2);
        assert_eq!(h.last_error.as_deref(), Some("boom"));
        let r2 = router();
        r2.report(
            &plan[0],
            &Outcome::Failure {
                class: ErrorClass::Request,
                retry_after: None,
                message: "é".repeat(1000),
            },
            now,
        );
        let h = r2
            .health_snapshot(now)
            .into_iter()
            .find(|h| h.account_id == "a1")
            .expect("a1");
        assert_eq!(h.last_error.map(|e| e.chars().count()), Some(301));
    }

    #[test]
    fn budget_exhaustion_skips_tier_and_resets_next_day() {
        let r = router();
        let now = Instant::now();
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        r.record_spend(&plan[0], 0.6, "2026-12-21");
        assert_eq!(r.plan(&req("hub/main"), now).expect("plan").len(), 3);
        r.record_spend(&plan[0], 0.5, "2026-12-21");
        assert!((r.tier_spend("main", "primary") - 1.1).abs() < 1e-9);
        let p = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(ids(&p), vec!["b1:beta/beta-mid"]);
        assert!(
            p[0].reason
                .contains("main/primary daily budget $1.00 exhausted"),
            "{}",
            p[0].reason
        );
        r.roll_day("2026-12-22");
        assert_eq!(r.tier_spend("main", "primary"), 0.0);
        assert_eq!(r.plan(&req("hub/main"), now).expect("plan").len(), 3);
        // Direct attempts carry no tier: spend is ignored.
        let d = r.plan(&req("alpha/alpha-big"), now).expect("plan");
        r.record_spend(&d[0], 5.0, "2026-12-22");
        assert_eq!(r.tier_spend("main", "primary"), 0.0);
        // A new day via record_spend also resets.
        r.record_spend(&plan[0], 2.0, "2026-12-22");
        r.record_spend(&plan[2], 0.1, "2026-12-23");
        assert_eq!(r.tier_spend("main", "primary"), 0.0);
    }

    #[test]
    fn capability_and_context_skips() {
        let r = router();
        let now = Instant::now();
        let mut q = req("hub/small");
        q.needs_tools = true;
        match r.plan(&q, now) {
            Err(RouteError::AllUnavailable(reasons)) => {
                assert_eq!(
                    reasons,
                    vec!["alpha/alpha-small lacks tool support".to_string()]
                )
            }
            other => panic!("unexpected {other:?}"),
        }
        let mut q = req("hub/small");
        q.needs_vision = true;
        assert!(matches!(
            r.plan(&q, now),
            Err(RouteError::AllUnavailable(_))
        ));
        let mut q = req("hub/small");
        q.approx_input_tokens = 96; // > 100 * 0.95
        match r.plan(&q, now) {
            Err(RouteError::AllUnavailable(reasons)) => {
                assert!(reasons[0].contains("context 100"), "{reasons:?}")
            }
            other => panic!("unexpected {other:?}"),
        }
        q.approx_input_tokens = 95;
        assert!(r.plan(&q, now).is_ok());
        // Big request skips primary (context 1000*0.95) → nothing; mid-size goes through.
        let mut q = req("hub/main");
        q.approx_input_tokens = 960;
        assert!(matches!(
            r.plan(&q, now),
            Err(RouteError::AllUnavailable(_))
        ));
        // Unlisted open-catalog models are assumed capable.
        let mut q = req("orx/some/unlisted");
        q.needs_tools = true;
        q.needs_vision = true;
        q.approx_input_tokens = 10_000_000;
        assert_eq!(
            ids(&r.plan(&q, now).expect("plan")),
            vec!["o1:orx/some/unlisted"]
        );
        // Listed open-catalog model without tools is skipped.
        let mut q = req("orx/vendor/listed");
        q.needs_tools = true;
        assert!(matches!(
            r.plan(&q, now),
            Err(RouteError::AllUnavailable(_))
        ));
    }

    #[test]
    fn model_map_glob_first() {
        let r = router();
        let mut cfg = r.config();
        cfg.model_map.insert("claude-*".into(), "hub/small".into());
        cfg.model_map
            .insert("claude-opus-*".into(), "beta/beta-mid".into());
        cfg.model_map.insert("alpha-big".into(), "hub/small".into());
        r.set_config(cfg);
        let now = Instant::now();
        let p = r.plan(&req("claude-sonnet-4-5"), now).expect("plan");
        assert_eq!(
            ids(&p),
            vec!["a1:alpha/alpha-small", "a2:alpha/alpha-small"]
        );
        assert!(
            p[0].reason
                .starts_with("model_map 'claude-*' → hub/small; small/only #1"),
            "{}",
            p[0].reason
        );
        // Longest pattern wins.
        let p = r.plan(&req("Claude-Opus-5"), now).expect("plan");
        assert_eq!(ids(&p), vec!["b1:beta/beta-mid"]);
        assert_eq!(p[0].profile, None);
        // model_map beats a bare id the registry knows.
        let p = r.plan(&req("alpha-big"), now).expect("plan");
        assert_eq!(p[0].model, "alpha-small");
    }

    #[test]
    fn glob() {
        assert!(glob_match("claude-*", "claude-x"));
        assert!(glob_match("*", ""));
        assert!(glob_match("*-mini", "gpt-6-mini"));
        assert!(glob_match("a*b*c", "aXXbYYc"));
        assert!(glob_match("GPT-*", "gpt-6"));
        assert!(!glob_match("claude-*", "gpt"));
        assert!(!glob_match("a*b", "ab-c"));
        assert!(glob_match("exact", "EXACT"));
    }

    #[test]
    fn provider_model_and_nested_openrouter_ids() {
        let r = router();
        let now = Instant::now();
        let p = r.plan(&req("orx/vendor/listed"), now).expect("plan");
        assert_eq!(ids(&p), vec!["o1:orx/vendor/listed"]);
        assert_eq!(p[0].reason, "direct #1: orx/vendor/listed via 'OR key'");
        let p = r.plan(&req("alpha/ALPHA-BIG-20261201"), now).expect("plan");
        assert_eq!(
            p[0].model, "alpha-big",
            "aliases resolve to the canonical id"
        );
        // Closed catalog + unknown model → default profile.
        let p = r.plan(&req("alpha/nope"), now).expect("plan");
        assert_eq!(p[0].profile.as_deref(), Some("main"));
    }

    #[test]
    fn bare_model_id_targets_every_listing_provider() {
        let r = router();
        r.set_accounts(vec![acct("b1", "beta", "B"), acct("g1", "gamma", "G")]);
        let now = Instant::now();
        let p = r.plan(&req("shared"), now).expect("plan");
        assert_eq!(ids(&p), vec!["b1:beta/shared", "g1:gamma/shared"]);
        assert_eq!(p[1].reason, "direct #2: gamma/shared via 'G'");
        let p = r.plan(&req("vendor/listed"), now);
        // Listed only by orx, which has no account here → default profile (main) → beta.
        let p = p.expect("plan");
        assert_eq!(ids(&p), vec!["b1:beta/beta-mid"]);
        assert!(
            p[0].reason
                .starts_with("no enabled account for orx/vendor/listed, using hub/main;"),
            "{}",
            p[0].reason
        );
    }

    #[test]
    fn unknown_model_uses_default_profile() {
        let r = router();
        let now = Instant::now();
        let p = r.plan(&req("totally-unknown"), now).expect("plan");
        assert_eq!(p[0].profile.as_deref(), Some("main"));
        assert!(
            p[0].reason
                .starts_with("'totally-unknown' not recognised, using hub/main;"),
            "{}",
            p[0].reason
        );
        assert_eq!(
            r.plan(&req("hub/missing"), now),
            Err(RouteError::UnknownModel("hub/missing".into()))
        );
        let mut cfg = r.config();
        cfg.default_profile = "gone".into();
        r.set_config(cfg);
        assert!(matches!(
            r.plan(&req("totally-unknown"), now),
            Err(RouteError::UnknownModel(_))
        ));
    }

    #[test]
    fn no_accounts_and_disabled_accounts() {
        let r = router();
        let now = Instant::now();
        r.set_accounts(vec![]);
        assert_eq!(
            r.plan(&req("hub/main"), now),
            Err(RouteError::NoAccounts("hub/main".into()))
        );
        let mut disabled = acct("a1", "alpha", "Work");
        disabled.enabled = false;
        r.set_accounts(vec![disabled, acct("b1", "beta", "B")]);
        let p = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(ids(&p), vec!["b1:beta/beta-mid"]);
        let h = r.health_snapshot(now);
        assert_eq!(
            h.iter()
                .find(|h| h.account_id == "a1")
                .map(|h| h.state.as_str()),
            Some("disabled")
        );
    }

    #[test]
    fn attempts_are_deduplicated_and_capped() {
        let mut reg = Registry::default();
        reg.insert(provider(
            "p",
            false,
            vec![model("m", 1000, ALL), model("n", 1000, ALL)],
        ));
        let tier = Tier {
            name: "t".into(),
            targets: vec!["p/m".into(), "p/m".into(), "p/n".into()],
            daily_budget_usd: None,
        };
        let cfg = RouterConfig {
            profiles: vec![Profile {
                id: "x".into(),
                description: String::new(),
                tiers: vec![tier],
            }],
            default_profile: "x".into(),
            model_map: BTreeMap::new(),
            combos: Vec::new(),
            ..Default::default()
        };
        let r = Router::new(Arc::new(reg), cfg);
        r.set_accounts(
            (0..6)
                .map(|i| acct(&format!("k{i}"), "p", &format!("K{i}")))
                .collect(),
        );
        let p = r.plan(&req("hub/x"), Instant::now()).expect("plan");
        assert_eq!(p.len(), MAX_ATTEMPTS);
        let uniq: HashSet<(String, String)> = p
            .iter()
            .map(|a| (a.account_id.clone(), a.model.clone()))
            .collect();
        assert_eq!(uniq.len(), p.len());
        assert_eq!(p.iter().filter(|a| a.model == "m").count(), 6);
    }

    #[test]
    fn set_accounts_keeps_health_of_existing_accounts() {
        let r = router();
        let now = Instant::now();
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        r.report(&plan[0], &fail(ErrorClass::Credential, None), now);
        r.set_accounts(vec![acct("a1", "alpha", "Work renamed")]);
        let h = r.health_snapshot(now);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].state, "cooldown");
    }

    #[test]
    fn classify_table() {
        use ErrorClass::*;
        let cases: &[(u16, &str, ErrorClass)] = &[
            (0, "connection refused", Transient),
            (408, "", Transient),
            (500, "internal error", Transient),
            (502, "bad gateway", Transient),
            (503, "", Transient),
            (529, r#"{"type":"overloaded_error"}"#, Transient),
            (
                500,
                "This model's maximum context length is 128000 tokens",
                ContextOverflow,
            ),
            (401, "invalid x-api-key", Credential),
            (403, "permission denied", Credential),
            (402, "payment required", Credential),
            (429, "rate limit exceeded", RateLimit),
            (429, "Too many tokens per minute", RateLimit),
            (
                429,
                r#"{"error":{"code":"insufficient_quota"}}"#,
                Credential,
            ),
            (429, "Quota Exceeded for this project", Credential),
            (
                400,
                "Your credit balance is too low to access the API",
                Credential,
            ),
            (
                400,
                r#"{"code":"context_length_exceeded"}"#,
                ContextOverflow,
            ),
            (
                400,
                "prompt is too long: 250000 tokens > 200000 maximum",
                ContextOverflow,
            ),
            (400, "input exceeds the context window", ContextOverflow),
            (413, "Request too large: too many tokens", ContextOverflow),
            (422, "Maximum Context exceeded", ContextOverflow),
            (413, "payload too large", Request),
            (400, "invalid tool schema", Request),
            (404, "model not found", Request),
            (422, "unprocessable", Request),
        ];
        for (status, body, want) in cases {
            assert_eq!(
                classify(*status, body),
                *want,
                "status {status} body {body:?}"
            );
        }
        assert!(Transient.should_fallback());
        assert!(!Request.should_fallback());
    }

    #[test]
    fn default_profiles_targets_exist_in_builtin_registry() {
        let reg = Registry::builtin();
        let profiles = default_profiles();
        let names: Vec<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            names,
            vec!["best", "balanced", "subscription", "cheap", "free"]
        );
        for p in &profiles {
            assert!(!p.tiers.is_empty());
            for t in &p.tiers {
                assert!(!t.targets.is_empty(), "{}/{}", p.id, t.name);
                for target in &t.targets {
                    let (prov, model) = target.split_once('/').expect("provider/model");
                    let provider = reg
                        .get(prov)
                        .unwrap_or_else(|| panic!("{target}: unknown provider"));
                    assert!(
                        provider.model(model).is_some(),
                        "{target}: model not listed in registry"
                    );
                }
            }
        }
        let balanced = profiles
            .iter()
            .find(|p| p.id == "balanced")
            .expect("balanced");
        let tiers: Vec<&str> = balanced.tiers.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(tiers, vec!["primary", "cheap", "local"]);
        assert_eq!(RouterConfig::default().default_profile, "balanced");
    }

    #[test]
    fn free_profile_uses_only_free_tier_models() {
        let reg = Registry::builtin();
        let free = default_profiles()
            .into_iter()
            .find(|p| p.id == FREE_PROFILE)
            .expect("hub/free");
        let tiers: Vec<&str> = free.tiers.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(tiers, vec!["free", "local"]);
        for t in &free.tiers {
            for target in &t.targets {
                let (prov, model) = target.split_once('/').expect("provider/model");
                let p = reg.get(prov).expect("provider");
                if t.name == "local" {
                    assert_eq!(p.tier, "local", "{target}");
                    continue;
                }
                assert!(
                    p.is_free_tier_model(model),
                    "{target} is not listed in {prov}'s [free_tier]"
                );
            }
        }
        // Strongest free coding model first.
        assert_eq!(free.tiers[0].targets[0], "nvidia/moonshotai/kimi-k3");
    }

    #[test]
    fn hub_free_plans_free_targets_in_order() {
        let r = Router::new(Arc::new(Registry::builtin()), RouterConfig::default());
        r.set_accounts(vec![
            acct("gm", "gemini", "Gemini free"),
            acct("gq", "groq", "Groq free"),
            acct("an", "anthropic", "Paid"),
            acct("ol", "ollama", "Local"),
        ]);
        let now = Instant::now();
        let p = r.plan(&req("hub/free"), now).expect("plan");
        assert_eq!(
            ids(&p),
            vec![
                "gm:gemini/gemini-3.8-flash",
                "gq:groq/qwen/qwen3.8-27b",
                "gq:groq/openai/gpt-oss-120b",
                "gm:gemini/gemini-3.5-flash-lite",
                "ol:ollama/qwen3-coder",
                "ol:ollama/qwen3.5",
            ]
        );
        assert!(p.iter().all(|a| a.profile.as_deref() == Some(FREE_PROFILE)));
        // A paid-only setup has nothing to offer hub/free.
        r.set_accounts(vec![acct("an", "anthropic", "Paid")]);
        assert!(matches!(
            r.plan(&req("hub/free"), now),
            Err(RouteError::NoAccounts(_))
        ));
    }

    fn sreq(model: &str, session: &str) -> RouteRequest {
        RouteRequest {
            model: model.into(),
            session: Some(session.into()),
            ..Default::default()
        }
    }

    #[test]
    fn sticky_session_keeps_account_while_new_sessions_rotate() {
        let r = router();
        let now = Instant::now();
        let first = r.plan(&sreq("hub/main", "s1"), now).unwrap();
        assert!(!first[0].reason.contains("sticky"));
        r.stick("s1", &first[0], now);
        // Other sessions keep rotating across alpha's two accounts.
        let other = r.plan(&sreq("hub/main", "s2"), now).unwrap();
        assert_ne!(other[0].account_id, first[0].account_id);
        for _ in 0..3 {
            let p = r.plan(&sreq("hub/main", "s1"), now).unwrap();
            assert_eq!(p[0].account_id, first[0].account_id);
            assert_eq!(p[0].model, first[0].model);
            assert!(p[0].reason.starts_with("sticky:"), "{}", p[0].reason);
            assert_eq!(p.len(), ids(&p).len());
        }
    }

    #[test]
    fn sticky_breaks_on_cooldown_and_repins_after_failover() {
        let r = router();
        let now = Instant::now();
        let first = r.plan(&sreq("hub/main", "s"), now).unwrap();
        r.stick("s", &first[0], now);
        r.report(&first[0], &fail(ErrorClass::RateLimit, None), now);
        let p = r.plan(&sreq("hub/main", "s"), now).unwrap();
        assert_ne!(p[0].account_id, first[0].account_id);
        assert!(p[0]
            .reason
            .starts_with("sticky target alpha/alpha-big unavailable"));
        assert!(r.sticky_target("s", now).is_none(), "entry dropped");
        r.stick("s", &p[0], now);
        let again = r.plan(&sreq("hub/main", "s"), now).unwrap();
        assert_eq!(again[0].account_id, p[0].account_id);
        assert!(again[0].reason.starts_with("sticky:"));
    }

    #[test]
    fn sticky_breaks_on_credential_quota_and_disabled() {
        let r = router();
        let now = Instant::now();
        let first = r.plan(&sreq("hub/main", "s"), now).unwrap();
        r.stick("s", &first[0], now);
        r.report(
            &first[0],
            &Outcome::Failure {
                class: ErrorClass::Credential,
                retry_after: None,
                message: "HTTP 402 insufficient credit".into(),
            },
            now,
        );
        let p = r.plan(&sreq("hub/main", "s"), now).unwrap();
        assert_ne!(p[0].account_id, first[0].account_id);
        // Account removed from the config: entry is forgotten.
        r.stick("s", &p[0], now);
        r.set_accounts(vec![acct("b1", "beta", "Beta key")]);
        assert!(r.sticky_target("s", now).is_none());
    }

    #[test]
    fn sticky_expires_and_can_be_disabled() {
        let r = router();
        let now = Instant::now();
        let first = r.plan(&sreq("hub/main", "s"), now).unwrap();
        r.stick("s", &first[0], now);
        let later = now + Duration::from_secs(3601);
        assert!(r.sticky_target("s", later).is_none());
        let mut cfg = r.config();
        cfg.sticky.enabled = false;
        r.set_config(cfg);
        r.stick("s", &first[0], now);
        assert!(r.sticky_target("s", now).is_none());
        let p = r.plan(&sreq("hub/main", "s"), now).unwrap();
        assert!(!p[0].reason.contains("sticky"));
    }

    #[test]
    fn sticky_target_beyond_attempt_cap_is_still_found() {
        let mut reg = Registry::default();
        reg.insert(provider("p", false, vec![model("m", 1000, ALL)]));
        let cfg = RouterConfig {
            profiles: vec![],
            default_profile: "x".into(),
            ..Default::default()
        };
        let r = Router::new(Arc::new(reg), cfg);
        r.set_accounts(
            (0..12)
                .map(|i| acct(&format!("k{i}"), "p", &format!("K{i}")))
                .collect(),
        );
        let now = Instant::now();
        let target = Attempt {
            provider: "p".into(),
            model: "m".into(),
            account_id: "k11".into(),
            profile: None,
            tier: None,
            reason: String::new(),
        };
        r.stick("s", &target, now);
        let p = r.plan(&sreq("p/m", "s"), now).unwrap();
        assert_eq!(p.len(), MAX_ATTEMPTS);
        assert_eq!(p[0].account_id, "k11");
    }

    #[test]
    fn free_exclusions_skip_only_hub_free() {
        let r = Router::new(Arc::new(Registry::builtin()), RouterConfig::default());
        r.set_accounts(vec![
            acct("nv", "nvidia", "NIM"),
            acct("co", "cohere", "Cohere trial"),
            acct("gm", "gemini", "Gemini free"),
        ]);
        let now = Instant::now();
        let before = r.plan(&req("hub/free"), now).unwrap();
        assert!(before.iter().any(|a| a.provider == "nvidia"));
        assert!(before.iter().any(|a| a.provider == "cohere"));
        r.set_free_exclusions(vec![
            ("nvidia".into(), "trial terms".into()),
            ("cohere".into(), "trial terms".into()),
        ]);
        let after = r.plan(&req("hub/free"), now).unwrap();
        assert!(
            after.iter().all(|a| a.provider == "gemini"),
            "{:?}",
            ids(&after)
        );
        assert!(after[0]
            .reason
            .contains("nvidia/moonshotai/kimi-k3: trial terms"));
        assert_eq!(r.free_exclusion("nvidia").as_deref(), Some("trial terms"));
        // A direct request is the admin's explicit choice.
        let direct = r.plan(&req("nvidia/moonshotai/kimi-k3"), now).unwrap();
        assert_eq!(direct[0].provider, "nvidia");
        // Only trial providers configured → nothing usable in hub/free.
        r.set_accounts(vec![acct("nv", "nvidia", "NIM")]);
        assert!(matches!(
            r.plan(&req("hub/free"), now),
            Err(RouteError::AllUnavailable(_))
        ));
    }

    #[test]
    fn router_config_fields_are_optional() {
        let cfg: RouterConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(cfg, RouterConfig::default());
        let cfg: RouterConfig =
            serde_json::from_value(serde_json::json!({"model_map": {"claude-*": "hub/cheap"}}))
                .unwrap();
        assert_eq!(cfg.profiles, default_profiles());
        assert_eq!(cfg.default_profile, "balanced");
        assert_eq!(cfg.model_map["claude-*"], "hub/cheap");
        let cfg: RouterConfig =
            serde_json::from_value(serde_json::json!({"default_profile": "cheap"})).unwrap();
        assert_eq!(cfg.profiles, default_profiles());
        assert_eq!(cfg.default_profile, "cheap");
        assert!(cfg.model_map.is_empty());
    }

    #[test]
    fn builtin_registry_end_to_end() {
        let r = Router::new(Arc::new(Registry::builtin()), RouterConfig::default());
        r.set_accounts(vec![
            acct("or", "openrouter", "OR"),
            acct("ds", "deepseek", "DS"),
        ]);
        let now = Instant::now();
        let p = r
            .plan(&req("openrouter/anthropic/claude-opus-5.5"), now)
            .expect("plan");
        assert_eq!(ids(&p), vec!["or:openrouter/anthropic/claude-opus-5.5"]);
        let p = r.plan(&req("hub/balanced"), now).expect("plan");
        assert_eq!(p[0].provider, "openrouter");
        assert_eq!(p[0].model, "anthropic/claude-sonnet-5.6");
        assert_eq!(p[1].model, "anthropic/claude-sonnet-5.5");
        assert!(p[0].reason.contains("skipped: "), "{}", p[0].reason);
        assert!(p.len() <= MAX_ATTEMPTS);
        // A bare OpenRouter slug resolves via find_model.
        let p = r
            .plan(&req("anthropic/claude-opus-5.5"), now)
            .expect("plan");
        assert_eq!(ids(&p), vec!["or:openrouter/anthropic/claude-opus-5.5"]);
    }

    #[test]
    fn claude_5_6_is_routable_and_preferred() {
        let r = Router::new(Arc::new(Registry::builtin()), RouterConfig::default());
        r.set_accounts(vec![acct("an", "anthropic", "Work")]);
        let now = Instant::now();
        for id in ["claude-opus-5-6", "anthropic/claude-opus-5-6"] {
            let p = r.plan(&req(id), now).expect("plan");
            assert_eq!(ids(&p), vec!["an:anthropic/claude-opus-5-6"], "{id}");
        }
        let p = r.plan(&req("claude-sonnet-5-6"), now).expect("plan");
        assert_eq!(ids(&p), vec!["an:anthropic/claude-sonnet-5-6"]);
        // hub/best: Fable 5.2 (frontier), then Opus 5.6 before Opus 5.5 (strong).
        let p = r.plan(&req("hub/best"), now).expect("plan");
        let models: Vec<&str> = p.iter().map(|a| a.model.as_str()).collect();
        assert_eq!(
            models[..3],
            ["claude-fable-5-2", "claude-opus-5-6", "claude-opus-5-5"]
        );
        // hub/balanced: Sonnet 5.6 first, Sonnet 5.5 right behind it.
        let p = r.plan(&req("hub/balanced"), now).expect("plan");
        assert_eq!(p[0].model, "claude-sonnet-5-6");
        assert_eq!(p[1].model, "claude-sonnet-5-5");
        let reg = Registry::builtin();
        for (prov, id) in [
            ("anthropic", "claude-opus-5-6"),
            ("anthropic", "claude-sonnet-5-6"),
            ("openrouter", "anthropic/claude-opus-5.6"),
            ("openrouter", "anthropic/claude-sonnet-5.6"),
        ] {
            let m = reg.get(prov).and_then(|p| p.model(id)).expect(id);
            assert!(m.history_immutable, "{prov}/{id}");
        }
    }

    #[test]
    fn set_registry_swaps_catalog() {
        let r = router();
        let now = Instant::now();
        r.set_accounts(vec![acct("n1", "newp", "New")]);
        // Unknown provider: falls back to the default profile (which has no accounts now).
        assert!(r.plan(&req("newp/new-model"), now).is_err());
        let mut reg = (*r.registry()).clone();
        reg.insert(provider("newp", false, vec![model("new-model", 1000, ALL)]));
        r.set_registry(Arc::new(reg));
        assert!(r.registry().get("newp").is_some());
        let p = r.plan(&req("newp/new-model"), now).expect("plan");
        assert_eq!(ids(&p), vec!["n1:newp/new-model"]);
    }

    fn bridge_registry() -> Arc<Registry> {
        let mut reg = (*registry()).clone();
        let mut b = provider("subcli", true, vec![model("default", 1000, &[])]);
        b.kind = hub_registry::ProviderKind::CliBridge;
        b.base_url = String::new();
        b.models[0].input_per_mtok = 0.0;
        b.models[0].output_per_mtok = 0.0;
        reg.insert(b);
        Arc::new(reg)
    }

    fn bridge_router() -> Router {
        let r = Router::new(
            bridge_registry(),
            RouterConfig {
                profiles: vec![Profile {
                    id: "sub".into(),
                    description: String::new(),
                    tiers: vec![
                        Tier {
                            name: "subscription".into(),
                            targets: vec!["subcli/default".into()],
                            daily_budget_usd: None,
                        },
                        Tier {
                            name: "api".into(),
                            targets: vec!["beta/beta-mid".into()],
                            daily_budget_usd: None,
                        },
                    ],
                }],
                default_profile: "sub".into(),
                model_map: BTreeMap::new(),
                combos: Vec::new(),
                ..Default::default()
            },
        );
        r.set_accounts(vec![
            acct("s1", "subcli", "Sub"),
            acct("b1", "beta", "Beta key"),
        ]);
        r
    }

    #[test]
    fn bridges_are_local_only_and_tools_do_not_skip_them_in_the_router() {
        let r = bridge_router();
        let now = Instant::now();
        let local = RouteRequest {
            model: "hub/sub".into(),
            local: true,
            ..Default::default()
        };
        assert_eq!(
            ids(&r.plan(&local, now).expect("plan")),
            vec!["s1:subcli/default", "b1:beta/beta-mid"]
        );
        // Tools: the router keeps the bridge; the server applies its tools policy.
        let tools = RouteRequest {
            needs_tools: true,
            ..local.clone()
        };
        assert_eq!(r.plan(&tools, now).expect("plan")[0].provider, "subcli");
        // Not from this computer (tunnel, LAN peer): the bridge is skipped with a reason.
        let remote = RouteRequest {
            local: false,
            ..local
        };
        let p = r.plan(&remote, now).expect("plan");
        assert_eq!(ids(&p), vec!["b1:beta/beta-mid"]);
        assert!(
            p[0].reason
                .contains("subcli/default: subscription bridges are local-only"),
            "{}",
            p[0].reason
        );
        // Vision still skips bridges (no vision capability).
        let vision = RouteRequest {
            model: "hub/sub".into(),
            local: true,
            needs_vision: true,
            ..Default::default()
        };
        assert_eq!(r.plan(&vision, now).expect("plan")[0].provider, "beta");
    }

    #[test]
    fn estimate_cost_caps_output_allowance_by_max_tokens() {
        let r = router();
        // alpha-big: $1/M in, $2/M out.
        let full = r.estimate_cost("alpha", "alpha-big", 1_000_000, None);
        assert!((full - (1.0 + 2.0 * OUTPUT_ALLOWANCE_TOKENS as f64 / 1e6)).abs() < 1e-9);
        let capped = r.estimate_cost("alpha", "alpha-big", 1_000_000, Some(10));
        assert!((capped - (1.0 + 20.0 / 1e6)).abs() < 1e-9);
        assert_eq!(r.estimate_cost("alpha", "nope", 1000, None), 0.0);
    }

    #[test]
    fn reservation_blocks_tier_until_released_or_settled() {
        let r = Arc::new(router());
        let now = Instant::now();
        let day = "2026-12-21";
        let plan = r.plan(&req("hub/main"), now).expect("plan");
        let a = &plan[0];
        assert_eq!(a.tier.as_deref(), Some("primary"));
        let res = r.reserve(a, 1.5, day).expect("first reservation fits");
        assert!((r.tier_reserved("main", "primary") - 1.5).abs() < 1e-9);
        // Reserved spend counts against the budget for planning and reserving.
        let p = r.plan(&req("hub/main"), now).expect("plan");
        assert_eq!(p[0].tier.as_deref(), Some("cheap"));
        assert!(
            p[0].reason.contains("reserved by in-flight requests"),
            "{}",
            p[0].reason
        );
        assert!(r.reserve(a, 0.1, day).is_err());
        // A failed attempt releases its reservation.
        drop(res);
        assert_eq!(r.tier_reserved("main", "primary"), 0.0);
        let res = r.reserve(a, 0.4, day).expect("fits again");
        res.settle(0.25, day);
        assert_eq!(r.tier_reserved("main", "primary"), 0.0);
        assert!((r.tier_spend("main", "primary") - 0.25).abs() < 1e-9);
        // Unbudgeted and direct attempts always pass and still record spend.
        let cheap = &plan[2];
        assert_eq!(cheap.tier.as_deref(), Some("cheap"));
        r.reserve(cheap, 99.0, day)
            .expect("no budget")
            .settle(0.5, day);
        assert!((r.tier_spend("main", "cheap") - 0.5).abs() < 1e-9);
        assert_eq!(r.tier_reserved("main", "cheap"), 0.0);
        // A new day clears reservations.
        let res = r.reserve(a, 0.5, day).expect("fits");
        r.roll_day("2026-12-22");
        assert_eq!(r.tier_reserved("main", "primary"), 0.0);
        res.settle(0.5, "2026-12-22");
        assert_eq!(r.tier_reserved("main", "primary"), 0.0);
        assert!((r.tier_spend("main", "primary") - 0.5).abs() < 1e-9);
    }

    #[test]
    fn parallel_requests_overshoot_budget_by_at_most_one_request() {
        const N: usize = 32;
        let r = Arc::new(router());
        let day = "2026-12-21";
        let budget = 1.0; // main/primary
        let input = 100_000;
        let est = r.estimate_cost("alpha", "alpha-big", input, Some(4096));
        assert!(est > 0.05 && est < 0.2, "{est}");
        let barrier = Arc::new(std::sync::Barrier::new(N));
        let admitted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let handles: Vec<_> = (0..N)
            .map(|_| {
                let (r, barrier, admitted) = (r.clone(), barrier.clone(), admitted.clone());
                std::thread::spawn(move || {
                    // (The test catalog's context windows are tiny; the estimate uses
                    // `input` directly.)
                    let rr = req("hub/main");
                    barrier.wait();
                    let plan = r.plan(&rr, Instant::now()).expect("plan");
                    for a in &plan {
                        let e = r.estimate_cost(&a.provider, &a.model, input, Some(4096));
                        let Ok(res) = r.reserve(a, e, day) else {
                            continue;
                        };
                        if a.tier.as_deref() == Some("primary") {
                            admitted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        }
                        // "Upstream call", then reconcile with the actual cost.
                        std::thread::sleep(Duration::from_millis(20));
                        res.settle(e, day);
                        break;
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("thread");
        }
        let spent = r.tier_spend("main", "primary");
        let admitted = admitted.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            spent <= budget + est + 1e-9,
            "overshoot: spent {spent} > {budget} + {est}"
        );
        assert!(spent >= budget - est, "budget was used: {spent}");
        assert!(admitted < N, "later requests fell through to the next tier");
        assert_eq!(r.tier_reserved("main", "primary"), 0.0, "nothing leaks");
        assert!(r.tier_spend("main", "cheap") > 0.0);
    }

    // ------------------------------------------------------------ quota (ADR-011)

    fn win(name: &str, limit: u64, remaining: u64, reset_s: u64) -> RateWindow {
        RateWindow {
            name: name.into(),
            limit: Some(limit),
            remaining: Some(remaining),
            reset_after: Some(Duration::from_secs(reset_s)),
        }
    }

    #[test]
    fn header_exhausted_account_is_skipped_until_reset() {
        let r = router();
        let now = Instant::now();
        let first = r.plan(&req("alpha/alpha-big"), now).unwrap();
        // Successful response that used the last request of a1's window.
        r.observe_rate_limits("a1", "alpha-big", &[win("requests", 100, 0, 30)], now);
        r.report(&first[0], &Outcome::Success { latency_ms: 10 }, now);
        for _ in 0..3 {
            let p = r.plan(&req("alpha/alpha-big"), now).unwrap();
            assert_eq!(ids(&p), vec!["a2:alpha/alpha-big"], "a1 skipped");
        }
        // Other models of the same account are not affected.
        let small = r.plan(&req("alpha/alpha-small"), now).unwrap();
        assert!(ids(&small).contains(&"a1:alpha/alpha-small".to_string()));
        // After the reset, a1 is back.
        let later = now + Duration::from_secs(31);
        let p = r.plan(&req("alpha/alpha-big"), later).unwrap();
        assert_eq!(p.len(), 2);
        let snap = r.quota_snapshot(later);
        let a1 = snap.iter().find(|s| s.account_id == "a1").unwrap();
        assert!(!a1.exhausted);
        assert_eq!(a1.windows[0].used_pct, Some(0.0), "reset passed");
    }

    #[test]
    fn header_exhausted_everywhere_reports_cooling_with_reset() {
        let r = router();
        let now = Instant::now();
        r.observe_rate_limits("a1", "alpha-big", &[win("tokens", 10, 0, 40)], now);
        r.observe_rate_limits("a2", "alpha-big", &[win("tokens", 10, 0, 20)], now);
        let f = r.plan_or_cooling(&req("alpha/alpha-big"), now).unwrap_err();
        assert_eq!(f.cooling.len(), 2);
        assert_eq!(f.cooling[0].attempt.account_id, "a2");
        assert_eq!(f.cooling[0].remaining, Duration::from_secs(20));
        assert_eq!(f.cooling[0].class, ErrorClass::RateLimit);
    }

    #[test]
    fn near_exhausted_account_is_deprioritised() {
        let r = router();
        let now = Instant::now();
        r.observe_rate_limits("a1", "alpha-big", &[win("requests", 100, 5, 60)], now);
        for _ in 0..4 {
            let p = r.plan(&req("alpha/alpha-big"), now).unwrap();
            assert_eq!(ids(&p), vec!["a2:alpha/alpha-big", "a1:alpha/alpha-big"]);
        }
        let h = r.health_snapshot(now);
        let a1 = h.iter().find(|h| h.account_id == "a1").unwrap();
        assert_eq!(a1.quota_used_pct, Some(95.0));
        assert_eq!(a1.quota_reset_ms, Some(60_000));
        assert_eq!(a1.quota_source.as_deref(), Some("headers"));
        assert_eq!(a1.state, "ok");
    }

    #[test]
    fn manual_quota_blocks_account_and_returns_after_reset() {
        let r = router();
        let now = Instant::now();
        r.set_manual_quota(
            "a1",
            Some(ManualQuota {
                used_fraction: 1.0,
                resets_in: Duration::from_secs(3600),
                exhausted: true,
                detail: "daily requests 100/100".into(),
            }),
            now,
        );
        for _ in 0..2 {
            let p = r.plan(&req("alpha/alpha-big"), now).unwrap();
            assert_eq!(ids(&p), vec!["a2:alpha/alpha-big"]);
        }
        r.set_manual_quota(
            "b1",
            Some(ManualQuota {
                used_fraction: 1.0,
                resets_in: Duration::from_secs(60),
                exhausted: true,
                detail: "daily requests 100/100".into(),
            }),
            now,
        );
        let e = r.plan(&req("beta/beta-mid"), now).unwrap_err().to_string();
        assert!(
            e.contains("quota exhausted (daily requests 100/100), resets in 60s"),
            "{e}"
        );
        // A success on another model does not lift a manual block.
        r.report(
            &Attempt {
                provider: "alpha".into(),
                model: "alpha-small".into(),
                account_id: "a1".into(),
                profile: None,
                tier: None,
                reason: String::new(),
            },
            &Outcome::Success { latency_ms: 1 },
            now,
        );
        let h = r.health_snapshot(now);
        let a1 = h.iter().find(|h| h.account_id == "a1").unwrap();
        assert_eq!(a1.state, "exhausted");
        assert_eq!(a1.quota_used_pct, Some(100.0));
        assert_eq!(a1.quota_source.as_deref(), Some("manual"));
        let later = now + Duration::from_secs(3601);
        assert_eq!(r.plan(&req("alpha/alpha-big"), later).unwrap().len(), 2);
        // Clearing removes the state.
        r.set_manual_quota("a1", None, later);
        assert!(r.quota_snapshot(later)[0].manual_used_pct.is_none());
    }

    #[test]
    fn observe_ignores_unknown_accounts_and_empty_windows() {
        let r = router();
        let now = Instant::now();
        r.observe_rate_limits("nope", "alpha-big", &[win("requests", 1, 0, 9)], now);
        r.observe_rate_limits("a1", "alpha-big", &[], now);
        assert!(r.quota_snapshot(now).iter().all(|s| s.windows.is_empty()));
    }

    // ------------------------------------------------------------ combos (ADR-012)

    fn combo(name: &str, strategy: ComboStrategy, targets: &[(&str, u32)]) -> Combo {
        Combo {
            name: name.into(),
            description: String::new(),
            strategy,
            targets: targets
                .iter()
                .map(|(t, w)| ComboTarget {
                    target: t.to_string(),
                    weight: *w,
                    class: None,
                })
                .collect(),
        }
    }

    fn router_with(combos: Vec<Combo>) -> Router {
        let r = router();
        let mut cfg = r.config();
        cfg.combos = combos;
        r.set_config(cfg);
        r
    }

    #[test]
    fn combo_fallback_resolves_in_order() {
        let r = router_with(vec![combo(
            "my-coder",
            ComboStrategy::Fallback,
            &[("beta/beta-mid", 1), ("alpha/alpha-big", 1)],
        )]);
        let now = Instant::now();
        for name in ["my-coder", "MY-CODER", "hub/my-coder"] {
            let p = r.plan(&req(name), now).unwrap();
            assert_eq!(p[0].provider, "beta", "{name}");
            assert_eq!(p[0].profile.as_deref(), Some("my-coder"));
            assert_eq!(p[0].tier.as_deref(), Some("fallback"));
            assert!(p[0].reason.contains("combo 'my-coder' (fallback)"));
            assert_eq!(p.len(), 3);
        }
        // model_map can point at a combo.
        let mut cfg = r.config();
        cfg.model_map.insert("gpt-*".into(), "my-coder".into());
        r.set_config(cfg);
        assert_eq!(r.plan(&req("gpt-9"), now).unwrap()[0].provider, "beta");
    }

    #[test]
    fn combo_round_robin_respects_weights() {
        let r = router_with(vec![combo(
            "rr",
            ComboStrategy::RoundRobin,
            &[("alpha/alpha-big", 3), ("beta/beta-mid", 1)],
        )]);
        let now = Instant::now();
        let firsts: Vec<String> = (0..8)
            .map(|_| r.plan(&req("rr"), now).unwrap()[0].provider.clone())
            .collect();
        assert_eq!(firsts.iter().filter(|p| *p == "alpha").count(), 6);
        assert_eq!(firsts.iter().filter(|p| *p == "beta").count(), 2);
        // The non-first targets stay as fallbacks.
        assert!(r
            .plan(&req("rr"), now)
            .unwrap()
            .iter()
            .any(|a| a.provider == "beta"));
    }

    #[test]
    fn combo_cheapest_first_orders_by_price() {
        let mut reg = (*registry()).clone();
        let mut cheap = model("cheapo", 1000, ALL);
        cheap.input_per_mtok = 0.1;
        cheap.output_per_mtok = 0.1;
        reg.insert(provider("delta", false, vec![cheap]));
        let r = Router::new(Arc::new(reg), r_cfg());
        r.set_accounts(vec![acct("a1", "alpha", "A"), acct("d1", "delta", "D")]);
        let mut cfg = r.config();
        cfg.combos = vec![combo(
            "cheap",
            ComboStrategy::CheapestFirst,
            &[("alpha/alpha-big", 1), ("delta/cheapo", 1)],
        )];
        r.set_config(cfg);
        let p = r.plan(&req("cheap"), Instant::now()).unwrap();
        assert_eq!(ids(&p), vec!["d1:delta/cheapo", "a1:alpha/alpha-big"]);
    }

    fn r_cfg() -> RouterConfig {
        RouterConfig {
            profiles: profiles(),
            default_profile: "main".into(),
            ..Default::default()
        }
    }

    #[test]
    fn combo_allowlist_filters_targets() {
        let r = router_with(vec![combo(
            "my-coder",
            ComboStrategy::Fallback,
            &[("beta/beta-mid", 1), ("alpha/alpha-big", 1)],
        )]);
        let now = Instant::now();
        let with = |allow: &[&str]| RouteRequest {
            model: "my-coder".into(),
            allowed_models: Some(allow.iter().map(|s| s.to_string()).collect()),
            ..Default::default()
        };
        // A glob grants only the targets it matches.
        let p = r.plan(&with(&["my-*", "alpha/*"]), now).unwrap();
        assert!(p.iter().all(|a| a.provider == "alpha"));
        assert!(p[0]
            .reason
            .contains("not allowed for this key: beta/beta-mid"));
        // Naming the combo exactly grants all of it.
        let p = r.plan(&with(&["my-coder"]), now).unwrap();
        assert_eq!(p[0].provider, "beta");
        let p = r.plan(&with(&["hub/my-coder"]), now).unwrap();
        assert_eq!(p[0].provider, "beta");
        // Nothing allowed → NotAllowed.
        let e = r.plan(&with(&["my-*"]), now).unwrap_err();
        assert!(matches!(e, RouteError::NotAllowed(_)), "{e:?}");
        // No allowlist → everything.
        assert_eq!(r.plan(&req("my-coder"), now).unwrap().len(), 3);
    }

    #[test]
    fn combo_uses_cooldowns_and_quota() {
        let r = router_with(vec![combo(
            "c",
            ComboStrategy::Fallback,
            &[("alpha/alpha-big", 1), ("beta/beta-mid", 1)],
        )]);
        let now = Instant::now();
        r.observe_rate_limits("a1", "alpha-big", &[win("requests", 5, 0, 60)], now);
        r.observe_rate_limits("a2", "alpha-big", &[win("requests", 5, 0, 60)], now);
        let p = r.plan(&req("c"), now).unwrap();
        assert_eq!(ids(&p), vec!["b1:beta/beta-mid"]);
    }

    #[test]
    fn combo_validation() {
        let reg = registry();
        let profiles = profiles();
        let ok = |c: &mut Combo| validate_combo(c, &reg, &profiles, &[]);
        let mut c = combo(
            "  My-Coder ",
            ComboStrategy::Fallback,
            &[(" alpha/alpha-big ", 1)],
        );
        ok(&mut c).unwrap();
        assert_eq!(c.name, "my-coder");
        assert_eq!(c.targets[0].target, "alpha/alpha-big");
        let mut c = combo(
            "hub/x1",
            ComboStrategy::Fallback,
            &[("orx/anything/goes", 1)],
        );
        ok(&mut c).unwrap();
        assert_eq!(c.name, "x1");
        for (name, targets, why) in [
            ("main", vec![("alpha/alpha-big", 1)], "profile"),
            ("alpha", vec![("alpha/alpha-big", 1)], "provider"),
            ("shared", vec![("alpha/alpha-big", 1)], "model"),
            ("hubby", vec![("alpha/alpha-big", 1)], "hub"),
            ("bad name", vec![("alpha/alpha-big", 1)], "must be"),
            ("-x", vec![("alpha/alpha-big", 1)], "must be"),
            ("x", vec![], "targets"),
            ("x", vec![("alpha", 1)], "provider/model"),
            ("x", vec![("zeta/m", 1)], "unknown provider"),
            ("x", vec![("alpha/nope", 1)], "catalog"),
            ("x", vec![("alpha/alpha-big", 0)], "weight"),
            (
                "x",
                vec![("alpha/alpha-big", 1), ("alpha/alpha-big", 1)],
                "twice",
            ),
        ] {
            let mut c = combo(name, ComboStrategy::Fallback, &targets);
            let e = ok(&mut c).unwrap_err();
            assert!(e.contains(why), "{name}: {e}");
        }
        let mut list = vec![
            combo("a1", ComboStrategy::Fallback, &[("alpha/alpha-big", 1)]),
            combo("A1", ComboStrategy::Fallback, &[("alpha/alpha-big", 1)]),
        ];
        let e = validate_combos(&mut list, &reg, &profiles).unwrap_err();
        assert!(e.contains("already exists"), "{e}");
    }

    #[test]
    fn combo_config_toml_shorthand() {
        let cfg: RouterConfig = serde_json::from_value(serde_json::json!({
            "combos": [{
                "name": "x",
                "strategy": "round-robin",
                "targets": ["alpha/alpha-big", {"target": "beta/beta-mid", "weight": 3}]
            }]
        }))
        .unwrap();
        let c = &cfg.combos[0];
        assert_eq!(c.strategy, ComboStrategy::RoundRobin);
        assert_eq!(c.targets[0].weight, 1);
        assert_eq!(c.targets[1].weight, 3);
        assert_eq!(cfg.default_profile, "balanced");
    }

    // ------------------------------------------------------- decision combos (ADR-017)

    fn decision_combo() -> Combo {
        let mut c = combo(
            "auto",
            ComboStrategy::Decision,
            &[("alpha/alpha-big", 1), ("beta/beta-mid", 1)],
        );
        c.targets[0].class = Some(TargetClass::Hard);
        c.targets[1].class = Some(TargetClass::Easy);
        c
    }

    fn dreq(class: Option<TargetClass>, note: &str) -> RouteRequest {
        RouteRequest {
            model: "auto".into(),
            decision: Some(RouteDecision {
                class,
                note: note.into(),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn decision_combo_orders_by_class() {
        let r = router_with(vec![decision_combo()]);
        let now = Instant::now();
        assert_eq!(r.decision_combo("auto").as_deref(), Some("auto"));
        assert_eq!(r.decision_combo("hub/AUTO").as_deref(), Some("auto"));
        assert_eq!(r.decision_combo("hub/main"), None);

        let easy = r
            .plan(
                &dreq(Some(TargetClass::Easy), "decision: easy (confidence 0.92)"),
                now,
            )
            .unwrap();
        assert_eq!(easy[0].provider, "beta");
        assert_eq!(easy[0].tier.as_deref(), Some("easy"));
        assert!(easy.iter().skip(1).all(|a| a.provider == "alpha"));
        assert!(
            easy[0].reason.starts_with(
                "decision: easy (confidence 0.92); combo 'auto' (decision); auto/easy #1"
            ),
            "{}",
            easy[0].reason
        );

        let hard = r
            .plan(&dreq(Some(TargetClass::Hard), "decision: hard"), now)
            .unwrap();
        assert_eq!(hard[0].provider, "alpha");
        assert_eq!(hard[0].tier.as_deref(), Some("hard"));
        assert_eq!(hard.last().unwrap().provider, "beta");

        // No verdict (timeout, error, off): hard first, easy as fallback.
        for rq in [dreq(None, "decision: failed (timeout)"), req("auto")] {
            let p = r.plan(&rq, now).unwrap();
            assert_eq!(p[0].provider, "alpha");
            assert_eq!(p.last().unwrap().provider, "beta");
        }
        let p = r.plan(&req("auto"), now).unwrap();
        assert!(
            p[0].reason
                .starts_with("decision: none; hard targets first"),
            "{}",
            p[0].reason
        );
    }

    #[test]
    fn decision_combo_respects_allowlist() {
        let r = router_with(vec![decision_combo()]);
        let now = Instant::now();
        let mut rq = dreq(Some(TargetClass::Easy), "decision: easy");
        rq.allowed_models = Some(vec!["alpha/*".into()]);
        let p = r.plan(&rq, now).unwrap();
        assert!(p.iter().all(|a| a.provider == "alpha"));
    }

    #[test]
    fn decision_combo_needs_both_classes() {
        let reg = registry();
        let profiles = profiles();
        let mut c = decision_combo();
        assert!(validate_combo(&mut c, &reg, &profiles, &[]).is_ok());
        c.targets[1].class = None; // defaults to hard
        let e = validate_combo(&mut c, &reg, &profiles, &[]).unwrap_err();
        assert!(e.contains("'easy' target"), "{e}");
        let cfg: RouterConfig = serde_json::from_value(serde_json::json!({
            "combos": [{
                "name": "auto",
                "strategy": "decision",
                "targets": [
                    {"target": "alpha/alpha-big", "class": "hard"},
                    {"target": "beta/beta-mid", "class": "easy"}
                ]
            }]
        }))
        .unwrap();
        assert_eq!(cfg.combos[0], decision_combo());
        let back = serde_json::to_value(&cfg.combos[0]).unwrap();
        assert_eq!(back["targets"][1]["class"], "easy");
        assert_eq!(back["strategy"], "decision");
    }
}
