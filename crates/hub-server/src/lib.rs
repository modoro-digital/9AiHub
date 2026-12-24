//! 9AIHub HTTP server: OpenAI/Anthropic-compatible proxy + admin API.
//!
//! [`start`] binds the listener, spawns the axum server on the current tokio
//! runtime and returns a [`ServerHandle`]. Dropping the handle does NOT stop the
//! server (the desktop shell relies on this); call [`ServerHandle::shutdown`].
#![forbid(unsafe_code)]

mod accounts;
mod admin;
mod audit;
mod auth;
mod bridge;
pub mod catalog;
mod cloudflare;
mod combos;
pub mod crypto;
mod custom;
mod decision;
mod events;
mod guard;
mod keys;
mod proxy;
mod public;
mod quota;
mod session;
mod shield;
mod state;
mod ui;
mod upstream;
mod usage;
mod util;
mod viewer;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::http::{header, HeaderName, HeaderValue, Method};
use axum::routing::{delete, get, patch, post};
use axum::Router as AxumRouter;
use hub_router::Router;
use hub_store::{Account, Config, SecretStore, Store};
use tower_http::cors::{AllowOrigin, CorsLayer};

pub use accounts::{check_username, create_user, reset_password, totp_secret_id};
pub use auth::{
    client_ip, server_client_ip, CSRF_HEADER, KEY_ID_HEADER, PLAIN_COOKIE, SECURE_COOKIE,
};
pub use bridge::account_id as bridge_account_id;
pub use keys::generate as generate_hub_key;
pub use public::{
    find_on_path, trycloudflare_url, TunnelStatus, CF_TOKEN_ID, CLOUDFLARED_HINT, TUNNEL_TOKEN_ID,
};
pub use state::{AppState, HubEvent};
pub use util::mask_key;
pub use viewer::{viewer_link, VIEW_HOSTS_ENV};

/// Whether this binary embeds the web dashboard (`embed-ui` feature + built UI).
pub fn ui_embedded() -> bool {
    ui::embedded()
}

/// Environment variable that allows binding a non-loopback host.
pub const ALLOW_REMOTE_ENV: &str = "NINEAIHUB_ALLOW_REMOTE";
/// Environment variable pointing at a built UI (`apps/desktop/dist`) to serve at `/`.
pub const UI_DIR_ENV: &str = "NINEAIHUB_UI_DIR";
/// `1` enables the Vite dev-server CORS origins (`localhost:1420`) in release builds.
pub const DEV_CORS_ENV: &str = "NINEAIHUB_DEV_CORS";
/// Max request body size (bytes).
pub const BODY_LIMIT: usize = 32 * 1024 * 1024;
/// `service` value of `GET /health`, used to recognise a running 9AIHub.
pub const HEALTH_SERVICE: &str = "9aihub";

pub struct ServerOptions {
    pub paths: hub_store::Paths,
    /// Overrides `config.host` for this run (not persisted).
    pub host: Option<String>,
    /// Overrides `config.port` for this run (not persisted). `Some(0)` = ephemeral port.
    pub port: Option<u16>,
}

pub struct ServerHandle {
    pub addr: SocketAddr,
    /// Proxy key for `/v1/*` (written into client configs).
    pub api_key: String,
    /// Admin token for `/api/*` (desktop app / CLI only).
    pub admin_token: String,
    state: Arc<AppState>,
    join: tokio::task::JoinHandle<()>,
}

impl ServerHandle {
    /// `http://<addr>`
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Shared server state (used by tests and the CLI).
    pub fn state(&self) -> &Arc<AppState> {
        &self.state
    }

    /// Gracefully stop the server and wait for it to finish (open streams are closed).
    pub async fn shutdown(self) {
        self.state.trigger_shutdown();
        let _ = tokio::time::timeout(Duration::from_secs(10), self.join).await;
    }

    /// Run until the server stops (after [`ServerHandle::shutdown`] from elsewhere or a fatal error).
    pub async fn wait(self) {
        let _ = self.join.await;
    }

    /// Run until Ctrl-C / SIGTERM, then shut down gracefully.
    pub async fn run_until_signal(self) {
        shutdown_signal().await;
        tracing::info!("shutting down");
        self.shutdown().await;
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']');
    if h.eq_ignore_ascii_case("localhost") {
        return true;
    }
    h.parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Start the server: load config, open the store, bind, and spawn serving.
/// Server mode comes from `[server]` in the config and the `NINEAIHUB_SERVER*`
/// environment variables.
pub async fn start(opts: ServerOptions) -> anyhow::Result<ServerHandle> {
    start_with_server(opts, None).await
}

/// [`start`] with explicit server mode settings (ADR-010) that replace
/// `[server]` + environment for this run (the CLI merges `--server` flags).
pub async fn start_with_server(
    opts: ServerOptions,
    server: Option<hub_store::ServerConfig>,
) -> anyhow::Result<ServerHandle> {
    let paths = opts.paths;
    paths
        .ensure_dirs()
        .with_context(|| format!("cannot create {}", paths.config_dir.display()))?;
    let first_run = !paths.config_file.exists();
    let mut config = Config::load_or_create(&paths.config_file)
        .with_context(|| format!("cannot load {}", paths.config_file.display()))?;
    let persisted_host = config.host.clone();
    let persisted_port = config.port;
    if let Some(h) = opts.host.filter(|h| !h.trim().is_empty()) {
        config.host = h;
    }
    if let Some(p) = opts.port {
        config.port = p;
    }
    let server_mode = server
        .unwrap_or_else(|| config.server.clone().with_env())
        .resolve()
        .context("invalid server mode settings")?;
    if let Some(m) = &server_mode {
        tracing::info!(
            public_url = %m.public_url,
            "server mode: every request is public (owner sign-in, hub keys); \
             CLI Bridge, tunnels and the admin token over HTTP are off"
        );
        if !is_loopback_host(&config.host) {
            tracing::info!(host = %config.host, "server mode: binding a non-loopback address");
        }
    } else if !is_loopback_host(&config.host) {
        let allowed = std::env::var(ALLOW_REMOTE_ENV)
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if !allowed {
            anyhow::bail!(
                "refusing to bind non-loopback host '{}': 9AIHub is a local router. \
                 Set {ALLOW_REMOTE_ENV}=1 to override (anyone who can reach the port and \
                 knows the API key can spend your provider credits)",
                config.host
            );
        }
        tracing::warn!(
            host = %config.host,
            "!!! binding a NON-LOOPBACK address ({ALLOW_REMOTE_ENV}=1). Every client on the network \
             that knows the API key can use your provider accounts. !!!"
        );
    }

    // Built-ins + the cached signed catalog (ADR-013) + user provider files.
    let cached_catalog = catalog::load_cached(&paths, &config.catalog);
    let (registry, catalog_report) = catalog::build_registry(&paths, cached_catalog.as_ref());
    let registry = Arc::new(registry);
    let store = Store::open(&paths.db_file)
        .with_context(|| format!("cannot open database {}", paths.db_file.display()))?;
    let secrets = SecretStore::open(&paths).context("invalid secrets key")?;
    if server_mode.is_some() && !secrets.is_encrypted() {
        anyhow::bail!(
            "server mode stores provider keys encrypted at rest: set {} (64 hex characters, \
             e.g. from `openssl rand -hex 32`) or {} (a file holding it, readable only by the hub)",
            hub_store::SECRETS_KEY_ENV,
            hub_store::SECRETS_KEY_FILE_ENV
        );
    }
    if secrets.is_encrypted() {
        secrets
            .seal_existing()
            .context("cannot read the encrypted secrets file")?;
    }

    let bind_host = config
        .host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    let bind_host = if bind_host.eq_ignore_ascii_case("localhost") {
        "127.0.0.1".to_string()
    } else {
        bind_host.to_string()
    };
    let ip: IpAddr = bind_host
        .parse()
        .with_context(|| format!("invalid host '{}'", config.host))?;
    let listener = match tokio::net::TcpListener::bind(SocketAddr::new(ip, config.port)).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            anyhow::bail!(
                "port {} is in use: is 9AIHub already running? use --port",
                config.port
            );
        }
        Err(e) => return Err(e).with_context(|| format!("cannot bind {}:{}", ip, config.port)),
    };
    let addr = listener.local_addr()?;

    if first_run && server_mode.is_none() {
        maybe_add_local_ollama(&store).await;
    }
    if server_mode.is_some() && matches!(store.owner(), Ok(None)) {
        tracing::warn!(
            "no owner account yet. Create it on the server: `9aihub user add <name> --owner` \
             (Docker: `docker compose exec 9aihub 9aihub user add <name> --owner`). \
             The dashboard has no setup page"
        );
    }

    let router = Arc::new(Router::new(registry.clone(), config.router.clone()));
    let api_key = config.api_key.clone();
    let admin_token = config.admin_token.clone();
    // Keep the persisted host/port in the in-memory config so saving settings does not
    // persist one-off CLI overrides.
    let mut mem_config = config.clone();
    mem_config.host = persisted_host;
    mem_config.port = persisted_port;
    let state = Arc::new(AppState::new(
        paths.clone(),
        mem_config,
        registry,
        router,
        store,
        secrets,
        addr,
    )?);
    state
        .catalog
        .init(&state.paths, cached_catalog, catalog_report);
    state.set_server_mode(server_mode);
    state.quota.refresh_all(&state);
    state.warm_budgets();
    state.prune_logs();

    let app = build_app(state.clone());
    let shutdown_state = state.clone();
    let join = tokio::spawn(async move {
        // TCP_NODELAY: without it Nagle + delayed ACK add ~40 ms to every SSE frame.
        let listener = axum::serve::ListenerExt::tap_io(listener, |tcp| {
            if let Err(e) = tcp.set_nodelay(true) {
                tracing::debug!(error = %e, "cannot set TCP_NODELAY");
            }
        });
        let res = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move { shutdown_state.wait_shutdown().await })
        .await;
        if let Err(e) = res {
            tracing::error!(error = %e, "server error");
        }
    });

    // Public access: start cloudflared when it was on, stop it on shutdown.
    if state.config.read().public.enabled {
        let st = state.clone();
        tokio::spawn(async move { public::start_tunnel(&st).await });
    }
    let pub_state = state.clone();
    tokio::spawn(async move {
        pub_state.wait_shutdown().await;
        pub_state.public.stop().await;
    });

    // Signed catalog: daily check (no-op until a public key is configured).
    catalog::spawn_auto_update(state.clone());

    // Daily maintenance: log retention pruning.
    let maint = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(6 * 3600));
        tick.tick().await;
        loop {
            tokio::select! {
                _ = tick.tick() => maint.prune_logs(),
                _ = maint.wait_shutdown() => break,
            }
        }
    });

    tracing::info!(%addr, "9AIHub listening");
    Ok(ServerHandle {
        addr,
        api_key,
        admin_token,
        state,
        join,
    })
}

/// Address local clients use to reach a hub configured with `cfg`
/// (`0.0.0.0`/`localhost` → `127.0.0.1`, IPv6 bracketed).
pub fn local_base_url(cfg: &Config) -> String {
    let host = match cfg.host.trim() {
        "0.0.0.0" | "" | "localhost" => "127.0.0.1".to_string(),
        "::" | "[::]" => "[::1]".to_string(),
        h if h.contains(':') && !h.starts_with('[') => format!("[{h}]"),
        h => h.to_string(),
    };
    format!("http://{host}:{}", cfg.port)
}

/// Whether a 9AIHub server answers at `base_url` (`GET /health` carries our
/// [`HEALTH_SERVICE`] signature). Used by the desktop app to attach to a hub
/// that `9aihub serve` already runs instead of failing with "port in use".
pub async fn is_9aihub_at(base_url: &str) -> bool {
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
    else {
        return false;
    };
    let url = format!("{}/health", base_url.trim_end_matches('/'));
    match client.get(url).send().await {
        Ok(r) if r.status().is_success() => r
            .json::<serde_json::Value>()
            .await
            .map(|v| {
                v.get("service").and_then(|s| s.as_str()) == Some(HEALTH_SERVICE)
                    && v.get("status").and_then(|s| s.as_str()) == Some("ok")
            })
            .unwrap_or(false),
        _ => false,
    }
}

/// First run only: if a local Ollama answers quickly, add an enabled keyless account.
async fn maybe_add_local_ollama(store: &Store) {
    let has = store
        .list_accounts()
        .map(|a| a.iter().any(|a| a.provider == "ollama"))
        .unwrap_or(true);
    if has {
        return;
    }
    let client = match reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(300))
        .build()
    {
        Ok(c) => c,
        Err(_) => return,
    };
    let ok = client
        .get("http://127.0.0.1:11434/api/tags")
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let acc = Account {
        id: util::new_account_id(),
        provider: "ollama".into(),
        label: "Local Ollama".into(),
        enabled: true,
        base_url: None,
        created_at_ms: util::now_ms(),
    };
    match store.insert_account(&acc) {
        Ok(()) => tracing::info!("detected local Ollama; added account 'Local Ollama'"),
        Err(e) => tracing::warn!(error = %e, "could not add Local Ollama account"),
    }
}

/// Whether the Vite dev-server origins are allowed (debug builds or [`DEV_CORS_ENV`]=1).
fn dev_cors() -> bool {
    cfg!(debug_assertions)
        || std::env::var(DEV_CORS_ENV)
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
}

fn cors_origins(dev: bool) -> Vec<&'static str> {
    let mut origins = vec![
        "tauri://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
    ];
    if dev {
        origins.extend(["http://localhost:1420", "http://127.0.0.1:1420"]);
    }
    origins
}

fn cors_layer() -> CorsLayer {
    let origins: Vec<HeaderValue> = cors_origins(dev_cors())
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            HeaderName::from_static("x-api-key"),
            HeaderName::from_static("anthropic-version"),
            HeaderName::from_static("anthropic-beta"),
            HeaderName::from_static(auth::CSRF_HEADER),
            HeaderName::from_static(auth::KEY_ID_HEADER),
        ])
        .expose_headers([
            HeaderName::from_static("x-9aihub-route"),
            HeaderName::from_static("x-9aihub-attempts"),
        ])
        .max_age(Duration::from_secs(600))
}

/// Build the axum application for `state` (exposed for embedding/tests).
pub fn build_app(state: Arc<AppState>) -> AxumRouter {
    let api = AxumRouter::new()
        .route("/api/status", get(admin::status))
        .route("/api/stats", get(usage::stats))
        .route("/api/usage/breakdown", get(usage::breakdown))
        .route("/api/usage/keys", get(usage::by_key))
        .route("/api/topology", get(usage::topology_view))
        .route("/api/requests", get(admin::requests))
        .route("/api/events", get(events::events))
        .route("/api/providers", get(admin::providers))
        .route("/api/providers/{id}/accounts", post(admin::add_account))
        .route("/api/custom-providers", post(custom::create))
        .route("/api/custom-providers/{id}", delete(custom::delete))
        .route(
            "/api/accounts/{id}",
            patch(admin::patch_account).delete(admin::delete_account),
        )
        .route("/api/accounts/{id}/test", post(admin::test_account))
        .route(
            "/api/profiles",
            get(admin::get_profiles).put(admin::put_profiles),
        )
        .route(
            "/api/settings",
            get(admin::get_settings).put(admin::put_settings),
        )
        .route("/api/clients", get(admin::clients))
        .route("/api/clients/{id}", get(admin::client_details))
        .route("/api/clients/{id}/connect", post(admin::connect_client))
        .route("/api/clients/{id}/preview", post(admin::preview_client))
        .route(
            "/api/clients/{id}/disconnect",
            post(admin::disconnect_client),
        )
        .route("/api/models", get(admin::models))
        // ADR-011 quota, ADR-012 combos (owner only).
        .route("/api/catalog", get(catalog::get).put(catalog::put))
        .route("/api/catalog/refresh", post(catalog::post_refresh))
        .route("/api/guard", get(guard::get))
        .route("/api/decision", get(decision::get).put(decision::put))
        .route(
            "/api/decision/key",
            axum::routing::put(decision::put_key).delete(decision::delete_key),
        )
        .route("/api/decision/test", post(decision::test))
        .route("/api/guard/{id}/resume", post(guard::resume))
        .route("/api/quota", get(quota::get))
        .route("/api/quota/config", axum::routing::put(quota::put_config))
        .route("/api/quota/refresh", post(quota::refresh))
        .route("/api/combos", get(combos::list).post(combos::create))
        .route(
            "/api/combos/{name}",
            axum::routing::put(combos::update).delete(combos::delete),
        )
        .route("/api/combos/{name}/test", post(combos::test))
        .route("/api/bridges", get(bridge::list))
        .route("/api/bridges/{id}", patch(bridge::patch))
        .route("/api/bridges/{id}/test", post(bridge::test))
        .route(
            "/api/share",
            get(viewer::get_share)
                .post(viewer::post_share)
                .delete(viewer::delete_share),
        )
        // ADR-008: accounts, hub keys, audit, public access (owner only).
        .route("/api/users", get(accounts::list).post(accounts::create))
        .route(
            "/api/users/{id}",
            patch(accounts::update).delete(accounts::delete),
        )
        .route(
            "/api/users/{id}/totp/setup",
            post(accounts::user_totp_setup),
        )
        .route(
            "/api/users/{id}/totp/enable",
            post(accounts::user_totp_enable),
        )
        .route("/api/keys", get(keys::list).post(keys::create))
        .route("/api/keys/{id}", patch(keys::update).delete(keys::revoke))
        .route("/api/audit", get(audit::list))
        .route("/api/public", get(public::get).patch(public::patch))
        .route(
            "/api/public/token",
            post(public::set_token).delete(public::delete_token),
        )
        .route("/api/public/zones", get(public::zones))
        .route("/api/public/setup", post(public::setup))
        .route("/api/public/quick", post(public::quick))
        .route("/api/public/start", post(public::start))
        .route("/api/public/stop", post(public::stop))
        // Any signed-in account: its own data only.
        .route("/api/me", get(accounts::me_get))
        .route("/api/me/keys", get(keys::my_keys))
        .route("/api/me/usage", get(keys::my_usage))
        .route("/api/me/models", get(keys::my_models))
        .route("/api/me/quota", get(quota::my_quota))
        .route("/api/me/password", post(accounts::me_password))
        .route("/api/me/totp/setup", post(accounts::me_totp_setup))
        .route("/api/me/totp/enable", post(accounts::me_totp_enable))
        .route("/api/me/totp/disable", post(accounts::me_totp_disable));

    // Sign-in (anonymous by necessity; rate-limited).
    let auth_routes = AxumRouter::new()
        .route("/auth/login", post(accounts::login))
        .route("/auth/login/totp", post(accounts::login_totp))
        .route("/auth/logout", post(accounts::logout))
        .route("/auth/session", get(accounts::session));

    // Read-only viewer API (ADR-007): `sk-hub-view-…` token, tunnels allowed.
    let view = AxumRouter::new()
        .route("/view/api/status", get(viewer::status))
        .route("/view/api/stats", get(viewer::stats))
        .route("/view/api/usage/breakdown", get(viewer::breakdown))
        .route("/view/api/topology", get(viewer::topology))
        .route("/view/api/requests", get(viewer::requests))
        .route("/view/api/providers", get(viewer::providers))
        .route("/view/api/events", get(viewer::events))
        .route("/view/api/quota", get(quota::view))
        .route("/view/api/{*rest}", axum::routing::any(viewer::not_found));

    let proxy = AxumRouter::new()
        .route("/v1/messages", post(proxy::anthropic_messages))
        .route("/v1/messages/count_tokens", post(proxy::count_tokens))
        .route("/v1/chat/completions", post(proxy::openai_chat))
        .route("/v1/responses", post(proxy::openai_responses))
        .route("/v1/models", get(proxy::list_models));

    let mut app = AxumRouter::new()
        .route("/health", get(admin::health))
        .merge(api)
        .merge(auth_routes)
        .merge(view)
        .merge(proxy)
        .route("/api/{*rest}", axum::routing::any(admin::api_not_found))
        .route("/v1/{*rest}", axum::routing::any(proxy::v1_not_found));

    // Web dashboard at `/` (NINEAIHUB_UI_DIR or the embedded build).
    app = ui::attach(app);

    // Body limit: requests with images can be large. Proxy handlers turn the
    // rejection into a 413 in the client's format.
    app.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        auth::require_key,
    ))
    .layer(axum::extract::DefaultBodyLimit::max(BODY_LIMIT))
    .layer(cors_layer())
    .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_cors_origins_only_when_enabled() {
        assert!(!cors_origins(false).iter().any(|o| o.contains("1420")));
        assert!(cors_origins(true).contains(&"http://localhost:1420"));
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("::1"));
        assert!(is_loopback_host("[::1]"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(!is_loopback_host("192.168.1.2"));
    }
}
