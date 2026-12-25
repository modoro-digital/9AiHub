//! Shared server state.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hub_registry::Registry;
use hub_router::{Attempt, Router, RouterConfig};
use hub_store::{Account, Config, Paths, RequestLog, SecretStore, ServerMode, Store};
use parking_lot::RwLock;
use tokio::sync::{broadcast, watch};

use crate::util;

/// Events published on the internal bus (consumed by `/api/events`).
#[derive(Debug, Clone)]
pub enum HubEvent {
    Request(Box<RequestLog>),
    /// Runaway Guard state change (ADR-015).
    Guard(Box<crate::guard::GuardEvent>),
}

pub struct AppState {
    pub paths: Paths,
    pub config: RwLock<Config>,
    /// Swappable provider catalog; read it with [`AppState::registry`].
    registry: RwLock<Arc<Registry>>,
    pub router: Arc<Router>,
    pub store: Store,
    pub secrets: SecretStore,
    /// Upstream client honouring system proxy settings.
    pub http: reqwest::Client,
    /// Upstream client for loopback targets (never proxied).
    pub http_local: reqwest::Client,
    pub events: broadcast::Sender<HubEvent>,
    pub started_at: Instant,
    pub addr: SocketAddr,
    accounts: RwLock<HashMap<String, Account>>,
    /// Secret cache: account id → secret (None = no secret stored).
    secret_cache: RwLock<HashMap<String, Option<String>>>,
    shutdown_tx: watch::Sender<bool>,
    /// Serialises custom provider file writes/deletes.
    pub(crate) provider_files: parking_lot::Mutex<()>,
    /// Per-token rate limit of the read-only viewer API.
    pub(crate) view_limiter: crate::viewer::RateLimiter,
    /// CLI Bridge run slots (ADR-009).
    pub(crate) bridges: crate::bridge::Bridges,
    /// Per-IP sign-in throttle (ADR-008).
    pub(crate) login_limiter: crate::viewer::RateLimiter,
    /// Pending TOTP challenges and enrolments.
    pub(crate) login: crate::accounts::LoginState,
    /// Per-key limit counters for hub-issued keys.
    pub(crate) key_limiter: crate::keys::KeyLimiter,
    /// Supervised `cloudflared` for public access.
    pub(crate) public: crate::public::PublicRuntime,
    /// Quota tracking (ADR-011).
    pub(crate) quota: crate::quota::QuotaTracker,
    /// Server mode (ADR-010) for this run; `None` = desktop/local hub.
    server: RwLock<Option<Arc<ServerMode>>>,
    /// Signed model & price catalog (ADR-013).
    pub(crate) catalog: crate::catalog::CatalogRuntime,
    /// Runaway Guard sessions (ADR-015).
    pub(crate) guard: crate::guard::Guard,
    /// Secret Shield stats and allowlist cache (ADR-015).
    pub(crate) shield: crate::shield::Shield,
    /// Decision router memo and counters (ADR-017).
    pub(crate) decision: crate::decision::DecisionRuntime,
}

impl AppState {
    pub fn new(
        paths: Paths,
        config: Config,
        registry: Arc<Registry>,
        router: Arc<Router>,
        store: Store,
        secrets: SecretStore,
        addr: SocketAddr,
    ) -> anyhow::Result<Self> {
        let ua = format!("9aihub/{}", env!("CARGO_PKG_VERSION"));
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_keepalive(Duration::from_secs(30))
            .tcp_nodelay(true)
            .user_agent(ua.clone())
            .build()?;
        let http_local = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_nodelay(true)
            .user_agent(ua)
            .build()?;
        let (events, _) = broadcast::channel(256);
        let (shutdown_tx, _) = watch::channel(false);
        Ok(Self {
            paths,
            config: RwLock::new(config),
            registry: RwLock::new(registry),
            router,
            store,
            secrets,
            http,
            http_local,
            events,
            started_at: Instant::now(),
            addr,
            accounts: RwLock::new(HashMap::new()),
            secret_cache: RwLock::new(HashMap::new()),
            shutdown_tx,
            provider_files: parking_lot::Mutex::new(()),
            view_limiter: crate::viewer::RateLimiter::default(),
            bridges: crate::bridge::Bridges::default(),
            login_limiter: crate::viewer::RateLimiter::new(
                crate::accounts::LOGIN_BURST,
                crate::accounts::LOGIN_PER_SEC,
            ),
            login: crate::accounts::LoginState::default(),
            key_limiter: crate::keys::KeyLimiter::default(),
            public: crate::public::PublicRuntime::default(),
            quota: crate::quota::QuotaTracker::default(),
            server: RwLock::new(None),
            catalog: crate::catalog::CatalogRuntime::default(),
            guard: crate::guard::Guard::default(),
            shield: crate::shield::Shield::default(),
            decision: crate::decision::DecisionRuntime::default(),
        })
    }

    /// Server mode settings for this run (ADR-010), if on.
    pub fn server_mode(&self) -> Option<Arc<ServerMode>> {
        self.server.read().clone()
    }

    /// Turn server mode on or off for this run (not persisted). Reloads
    /// accounts, because CLI Bridge accounts never exist in server mode.
    pub fn set_server_mode(&self, mode: Option<ServerMode>) {
        // ADR-014: on a shared server `hub/free` skips trial-only providers unless the
        // admin opted in.
        let exclude = mode
            .as_ref()
            .is_some_and(|m| !m.free_include_trial_providers);
        self.router.set_free_exclusions(if exclude {
            hub_router::SERVER_FREE_EXCLUDED
                .iter()
                .map(|(p, why)| (p.to_string(), why.to_string()))
                .collect()
        } else {
            Vec::new()
        });
        if mode
            .as_ref()
            .is_some_and(|m| m.free_include_trial_providers)
        {
            tracing::warn!(
                "server mode: hub/free includes NVIDIA NIM and Cohere trial keys \
                 (free_include_trial_providers). Their trial terms cover the key owner's own \
                 testing and evaluation; make sure your agreement allows a shared hub"
            );
        }
        *self.server.write() = mode.map(Arc::new);
        self.reload_accounts();
    }

    /// Current provider catalog (cheap `Arc` clone; hold it for the whole operation).
    pub fn registry(&self) -> Arc<Registry> {
        self.registry.read().clone()
    }

    /// Make `registry` live for the admin API, the proxy and the router.
    pub fn set_registry(&self, registry: Arc<Registry>) {
        self.router.set_registry(registry.clone());
        *self.registry.write() = registry;
    }

    /// Re-read built-in + signed catalog + user provider files and make them live.
    pub fn reload_registry(&self) -> Result<(), hub_registry::RegistryError> {
        let cur = self.catalog.current();
        let catalog = cur.as_deref().filter(|c| crate::catalog::applies(c));
        let (reg, rep) = Registry::with_catalog_and_overrides(&self.paths.providers_dir, catalog)?;
        self.catalog.set_report(rep);
        self.set_registry(Arc::new(reg));
        Ok(())
    }

    /// [`AppState::reload_registry`], falling back to built-ins + catalog on a bad user file.
    pub(crate) fn rebuild_registry(&self) {
        let cur = self.catalog.current();
        let (reg, rep) = crate::catalog::build_registry(&self.paths, cur.as_deref());
        self.catalog.set_report(rep);
        self.set_registry(Arc::new(reg));
    }

    /// Pick the HTTP client for `url` (loopback targets bypass proxies).
    pub fn client_for(&self, url: &str) -> &reqwest::Client {
        let host = reqwest::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        let h = host.trim_start_matches('[').trim_end_matches(']');
        let loopback = h.eq_ignore_ascii_case("localhost")
            || h.parse::<std::net::IpAddr>()
                .map(|ip| ip.is_loopback())
                .unwrap_or(false);
        if loopback {
            &self.http_local
        } else {
            &self.http
        }
    }

    /// Proxy key for `/v1/*`.
    pub fn api_key(&self) -> String {
        self.config.read().api_key.clone()
    }

    /// Admin token for `/api/*`.
    pub fn admin_token(&self) -> String {
        self.config.read().admin_token.clone()
    }

    /// Viewer token for `/view/api/*` (`None` = sharing off).
    pub fn viewer_token(&self) -> Option<String> {
        self.config.read().viewer_token.clone()
    }

    /// Re-read accounts from the store, add one synthetic account per enabled CLI
    /// bridge (ADR-009), and push them into the router.
    pub fn reload_accounts(&self) {
        match self.store.list_accounts() {
            Ok(mut list) => {
                list.extend(crate::bridge::accounts(self));
                self.router
                    .set_accounts(list.iter().map(Account::to_ref).collect());
                let mut map = self.accounts.write();
                map.clear();
                for a in list {
                    map.insert(a.id.clone(), a);
                }
            }
            Err(e) => tracing::error!(error = %e, "cannot load accounts"),
        }
    }

    pub fn account(&self, id: &str) -> Option<Account> {
        self.accounts.read().get(id).cloned()
    }

    pub fn accounts(&self) -> Vec<Account> {
        let mut v: Vec<Account> = self.accounts.read().values().cloned().collect();
        v.sort_by(|a, b| a.created_at_ms.cmp(&b.created_at_ms).then(a.id.cmp(&b.id)));
        v
    }

    /// Secret for an account (cached after first read).
    pub fn secret(&self, account_id: &str) -> Option<String> {
        if let Some(v) = self.secret_cache.read().get(account_id) {
            return v.clone();
        }
        let v = match self.secrets.get(account_id) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(account = account_id, error = %e, "cannot read secret");
                return None;
            }
        };
        self.secret_cache
            .write()
            .insert(account_id.to_string(), v.clone());
        v
    }

    pub fn forget_secret(&self, account_id: &str) {
        self.secret_cache.write().remove(account_id);
    }

    /// Seed tier budgets with today's spend already recorded in the ledger.
    pub fn warm_budgets(&self) {
        let day = util::today();
        self.router.roll_day(&day);
        match self.store.spend_by_tier(&day) {
            Ok(rows) => {
                for (profile, tier, usd) in rows {
                    let a = Attempt {
                        provider: String::new(),
                        model: String::new(),
                        account_id: String::new(),
                        profile: Some(profile),
                        tier: Some(tier),
                        reason: String::new(),
                    };
                    self.router.record_spend(&a, usd, &day);
                }
            }
            Err(e) => tracing::warn!(error = %e, "cannot read today's spend"),
        }
    }

    /// Point Cloudflare API calls at `base` (tests use a mock server).
    pub fn set_cloudflare_api_base(&self, base: Option<String>) {
        *self.public.api_base.write() = base;
    }

    /// Use `path` as the `cloudflared` binary instead of looking it up on PATH.
    pub fn set_cloudflared_binary(&self, path: Option<std::path::PathBuf>) {
        *self.public.binary.write() = path;
    }

    /// Current state of the supervised `cloudflared`.
    pub fn tunnel_status(&self) -> crate::public::TunnelStatus {
        self.public.status()
    }

    pub fn prune_logs(&self) {
        let now = util::now_ms();
        let _ = self.store.prune_sessions(now, crate::auth::SESSION_IDLE_MS);
        // Audit entries are kept for a year, key usage for ~13 months.
        let _ = self.store.prune_audit(now - 366 * 86_400_000);
        let _ = self.store.prune_key_usage(now - 400 * 86_400_000);
        let days = i64::from(self.config.read().retention_days.max(1));
        let cutoff = util::now_ms() - days * 86_400_000;
        match self.store.prune_older_than(cutoff) {
            Ok(0) => {}
            Ok(n) => tracing::info!(rows = n, "pruned old request logs"),
            Err(e) => tracing::warn!(error = %e, "log pruning failed"),
        }
    }

    pub fn router_config(&self) -> RouterConfig {
        self.config.read().router.clone()
    }

    /// Persist `cfg` to disk and make it live.
    pub fn save_config(&self, cfg: Config) -> hub_store::Result<()> {
        cfg.save(&self.paths.config_file)?;
        self.router.set_config(cfg.router.clone());
        let quota_changed = self.config.read().quota != cfg.quota;
        *self.config.write() = cfg;
        if quota_changed {
            self.quota.refresh_all(self);
        }
        Ok(())
    }

    pub fn publish(&self, log: RequestLog) {
        let _ = self.events.send(HubEvent::Request(Box::new(log)));
    }

    /// Persist the log off the async runtime, then broadcast it. Never fails.
    pub fn record(self: &Arc<Self>, log: RequestLog) {
        let st = self.clone();
        let write = move || {
            if let Err(e) = st.store.insert_request(&log) {
                tracing::warn!(error = %e, "cannot write request log");
            } else {
                st.quota.on_record(&st, &log);
            }
            st.publish(log);
        };
        // Also called from Drop guards, possibly while the runtime shuts down.
        match tokio::runtime::Handle::try_current() {
            Ok(h) => {
                h.spawn_blocking(write);
            }
            Err(_) => write(),
        }
    }

    pub fn trigger_shutdown(&self) {
        self.shutdown_tx.send_replace(true);
    }

    pub fn is_shutting_down(&self) -> bool {
        *self.shutdown_tx.borrow()
    }

    pub async fn wait_shutdown(&self) {
        let mut rx = self.shutdown_tx.subscribe();
        let _ = rx.wait_for(|v| *v).await;
    }
}
