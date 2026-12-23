//! `9aihub` — one local endpoint for every AI coding tool.
#![forbid(unsafe_code)]

mod bridge;
mod catalog;
mod combo;
mod guard;
mod prove;
mod remote;
mod share;

use std::io::{BufRead, IsTerminal, Write};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use hub_connect::{ConnectError, Env, HubEndpoint};
use hub_registry::{AuthKind, Registry};
use hub_store::{Account, Config, Paths, SecretStore, Store};
use serde_json::{json, Value};

#[derive(Parser)]
#[command(
    name = "9aihub",
    version,
    about = "9AIHub — one local endpoint for every AI coding tool",
    long_about = "Routes Claude Code, Codex, Cursor, Cline and OpenCode through one local \
                  endpoint with tiered fallback, multi-account rotation, cost tracking and \
                  Squeeze token savings.\n\nRun without a subcommand to start the server."
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Start the router (default when no subcommand is given)
    Serve {
        /// Host to bind (default from config: 127.0.0.1)
        #[arg(long, env = "NINEAIHUB_HOST")]
        host: Option<String>,
        /// Port to bind (default from config: 31391)
        #[arg(long, env = "NINEAIHUB_PORT")]
        port: Option<u16>,
        #[command(flatten)]
        server: ServerArgs,
    },
    /// Exit 0 when the hub on this machine answers `/health` (container healthcheck)
    Healthcheck,
    /// Point a client tool at 9AIHub (`9aihub clients` lists them)
    Connect {
        client: String,
        /// Map a model setting to a 9AIHub model, e.g. `--map opus=hub/best`
        /// (repeatable; settings per tool: docs/clients.md)
        #[arg(long = "map", value_name = "SETTING=MODEL")]
        map: Vec<String>,
    },
    /// Revert a client tool's configuration
    Disconnect { client: String },
    /// List supported client tools and their connection state
    Clients,
    /// Show the running server's status and today's usage
    Status,
    /// Print the proxy API key and the admin token (masked unless --show),
    /// or manage hub-issued /v1 keys: `key create|list|revoke`
    #[command(args_conflicts_with_subcommands = true)]
    Key {
        #[arg(long)]
        show: bool,
        #[command(subcommand)]
        cmd: Option<remote::KeyCmd>,
    },
    /// Dashboard accounts: add, list, disable, enable, delete, reset-password
    User {
        #[command(subcommand)]
        cmd: remote::UserCmd,
    },
    /// Public access through Cloudflare: setup, status, stop
    Public {
        #[command(subcommand)]
        cmd: remote::PublicCmd,
    },
    /// Add a provider API key. Reads the key from stdin: `echo $KEY | 9aihub add-key anthropic`
    AddKey {
        /// Provider id (see `9aihub providers`)
        provider: String,
        /// Display label for this account
        #[arg(long)]
        label: Option<String>,
        /// Override the provider base URL (e.g. remote Ollama or a proxy)
        #[arg(long)]
        base_url: Option<String>,
    },
    /// List providers and configured accounts
    Providers,
    /// Share a read-only dashboard link (phone / another machine). Creates the
    /// viewer token if missing; tunnels are optional and never bundled
    Share {
        /// Revoke the viewer token: every shared link stops working
        #[arg(long)]
        revoke: bool,
        /// Replace the viewer token (old links stop working)
        #[arg(long)]
        rotate: bool,
        /// Public host name viewers use (e.g. a tunnel or tailnet name); only
        /// the dashboard and the viewer API are served on it
        #[arg(long, value_name = "HOST")]
        host: Option<String>,
        /// Start (cloudflare) or explain (tailscale) a tunnel to this hub
        #[arg(long, value_enum)]
        tunnel: Option<share::Tunnel>,
    },
    /// Use a subscription through its official CLI (Claude Code, Codex, Gemini CLI).
    /// Experimental, off by default, local requests only
    Bridge {
        #[command(subcommand)]
        cmd: bridge::BridgeCmd,
    },
    /// Combo models: your own model names with an ordered fallback list
    /// (`combo add|list|rm|test`)
    Combo {
        #[command(subcommand)]
        cmd: combo::ComboCmd,
    },
    /// Runaway Guard: `guard list|resume <id>` (warned and blocked agent sessions,
    /// Secret Shield counts; see docs/runaway-guard.md)
    Guard {
        #[command(subcommand)]
        cmd: guard::GuardCmd,
    },
    /// Prove: replay your own commits on several models and grade them with your tests
    /// (`prove scan|tasks|drop|run|report`, see docs/prove.md)
    Prove {
        #[command(subcommand)]
        cmd: prove::ProveCmd,
    },
    /// Signed model & price catalog: `catalog status|update` (free, daily, see docs/catalog.md)
    Catalog {
        #[command(subcommand)]
        cmd: catalog::CatalogCmd,
    },
    /// Diagnose configuration, port, database, secrets and client connections
    Doctor {
        /// Also send a tiny test request through each enabled account (needs a running server)
        #[arg(long)]
        network: bool,
    },
}

/// Server mode flags (ADR-010). Each overrides `[server]` in config.toml and
/// the `NINEAIHUB_SERVER*` environment variables for this run.
#[derive(clap::Args, Default)]
struct ServerArgs {
    /// Run as a company hub on a server behind a reverse proxy: every request
    /// is treated as public (owner sign-in, hub keys); CLI Bridge, tunnels and
    /// the admin token over HTTP are off. Needs --public-url and a secrets key
    #[arg(long)]
    server: bool,
    /// Public URL people use, e.g. https://hub.example.com
    #[arg(long, value_name = "URL")]
    public_url: Option<String>,
    /// Reverse proxy IP or CIDR whose X-Forwarded-For is trusted (repeatable;
    /// loopback is always trusted)
    #[arg(long = "trusted-proxy", value_name = "IP/CIDR")]
    trusted_proxies: Vec<String>,
}

impl ServerArgs {
    /// `[server]` from the config, then the environment, then these flags.
    fn merge(&self, cfg: &Config) -> hub_store::ServerConfig {
        let mut s = cfg.server.clone().with_env();
        if self.server {
            s.enabled = true;
        }
        if let Some(u) = &self.public_url {
            s.public_url = Some(u.clone());
        }
        if !self.trusted_proxies.is_empty() {
            s.trusted_proxies = self.trusted_proxies.clone();
        }
        s
    }
}

/// Whether this machine's hub runs in server mode (config + environment).
fn server_mode(cfg: &Config) -> bool {
    cfg.server.clone().with_env().enabled
}

fn init_tracing(default: &str) {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .try_init();
}

fn main() {
    let cli = Cli::parse();
    let serve = matches!(cli.cmd, None | Some(Cmd::Serve { .. }));
    init_tracing(if serve { "info" } else { "warn" });
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("error: cannot start runtime: {e}");
            std::process::exit(1);
        }
    };
    let res = rt.block_on(run(cli));
    if let Err(e) = res {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    let paths = Paths::resolve();
    let cmd = match cli.cmd {
        Some(c) => c,
        // `9aihub` alone: same as `9aihub serve`, including its environment variables.
        None => match Cli::parse_from(["9aihub", "serve"]).cmd {
            Some(c) => c,
            None => Cmd::Serve {
                host: None,
                port: None,
                server: ServerArgs::default(),
            },
        },
    };
    match cmd {
        Cmd::Serve { host, port, server } => serve(paths, host, port, server).await,
        Cmd::Healthcheck => healthcheck(&paths).await,
        Cmd::Connect { client, map } => connect(&paths, &client, &map),
        Cmd::Disconnect { client } => disconnect(&client),
        Cmd::Clients => list_clients(&paths),
        Cmd::Status => status(&paths).await,
        Cmd::Key { cmd: Some(c), .. } => remote::key(&paths, c),
        Cmd::Key { show, cmd: None } => key(&paths, show),
        Cmd::User { cmd } => remote::user(&paths, cmd),
        Cmd::Public { cmd } => remote::public(&paths, cmd).await,
        Cmd::AddKey {
            provider,
            label,
            base_url,
        } => add_key(&paths, &provider, label, base_url).await,
        Cmd::Providers => providers(&paths).await,
        Cmd::Share {
            revoke,
            rotate,
            host,
            tunnel,
        } => {
            share::share(
                &paths,
                share::ShareArgs {
                    revoke,
                    rotate,
                    host,
                    tunnel,
                },
            )
            .await
        }
        Cmd::Bridge { cmd } => bridge::run(&paths, cmd).await,
        Cmd::Combo { cmd } => combo::run(&paths, cmd).await,
        Cmd::Catalog { cmd } => catalog::run(&paths, cmd).await,
        Cmd::Guard { cmd } => guard::run(&paths, cmd).await,
        Cmd::Prove { cmd } => prove::run(&paths, cmd).await,
        Cmd::Doctor { network } => doctor(&paths, network).await,
    }
}

// ------------------------------------------------------------------ helpers

fn load_config(paths: &Paths) -> Result<Config> {
    paths.ensure_dirs()?;
    Config::load_or_create(&paths.config_file)
        .with_context(|| format!("cannot read {}", paths.config_file.display()))
}

/// Address clients should use to reach the hub.
fn local_base_url(cfg: &Config) -> String {
    hub_server::local_base_url(cfg)
}

fn hub_endpoint(cfg: &Config) -> HubEndpoint {
    HubEndpoint {
        base_url: local_base_url(cfg),
        api_key: cfg.api_key.clone(),
        default_model: format!("hub/{}", cfg.router.default_profile),
    }
}

fn local_http() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(2))
        .build()
        .unwrap_or_default()
}

/// Is a 9AIHub server answering at the configured address?
async fn server_running(cfg: &Config) -> bool {
    let url = format!("{}/health", local_base_url(cfg));
    match local_http()
        .get(url)
        .timeout(Duration::from_secs(2))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .await
            .map(|v| v.get("status").and_then(Value::as_str) == Some("ok"))
            .unwrap_or(false),
        _ => false,
    }
}

async fn admin(
    cfg: &Config,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value> {
    if server_mode(cfg) {
        bail!(
            "this hub runs in server mode: the admin token is not accepted over HTTP. \
             Sign in to the dashboard as the owner, or use `9aihub user …` and `9aihub key …`, \
             which change the database directly"
        );
    }
    let url = format!("{}{path}", local_base_url(cfg));
    let mut rb = local_http()
        .request(method, &url)
        .bearer_auth(&cfg.admin_token)
        .timeout(Duration::from_secs(60));
    if let Some(b) = body {
        rb = rb.json(&b);
    }
    let resp = rb
        .send()
        .await
        .with_context(|| format!("cannot reach {url}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = v
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or(text);
        bail!("{status}: {msg}");
    }
    Ok(v)
}

/// Built-ins + the cached signed catalog (ADR-013) + user provider files.
fn registry(paths: &Paths) -> Registry {
    let catalog = std::fs::read_to_string(&paths.config_file)
        .ok()
        .and_then(|t| Config::parse(&t).ok())
        .map(|c| c.catalog)
        .unwrap_or_default();
    hub_server::catalog::registry_for(paths, &catalog)
}

fn mask(key: &str) -> String {
    hub_server::mask_key(key)
}

// -------------------------------------------------------------------- serve

async fn healthcheck(paths: &Paths) -> Result<()> {
    let cfg = Config::parse(&std::fs::read_to_string(&paths.config_file).unwrap_or_default())?;
    let port = std::env::var("NINEAIHUB_PORT")
        .ok()
        .and_then(|p| p.trim().parse::<u16>().ok())
        .unwrap_or(cfg.port);
    let url = format!("http://127.0.0.1:{port}/health");
    let ok = local_http()
        .get(&url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    if !ok {
        bail!("no healthy 9AIHub at {url}");
    }
    Ok(())
}

async fn serve(
    paths: Paths,
    host: Option<String>,
    port: Option<u16>,
    server: ServerArgs,
) -> Result<()> {
    // Read without creating: `start` creates the config and detects the first run.
    let cfg = match std::fs::read_to_string(&paths.config_file) {
        Ok(text) => Config::parse(&text)
            .with_context(|| format!("cannot read {}", paths.config_file.display()))?,
        Err(_) => Config::default(),
    };
    let server_cfg = server.merge(&cfg);
    let server_on = server_cfg.enabled;
    let handle = hub_server::start_with_server(
        hub_server::ServerOptions {
            paths: paths.clone(),
            host,
            port,
        },
        Some(server_cfg),
    )
    .await?;
    if server_on {
        return serve_server_banner(&paths, handle).await;
    }
    let base = handle.base_url();
    let accounts = handle.state().accounts();
    let enabled: Vec<String> = {
        let mut v: Vec<String> = accounts
            .iter()
            .filter(|a| a.enabled)
            .map(|a| a.provider.clone())
            .collect();
        v.dedup();
        v
    };
    let ui = hub_server::ui_embedded()
        || std::env::var_os(hub_server::UI_DIR_ENV).is_some_and(|v| !v.is_empty());
    let version = env!("CARGO_PKG_VERSION");
    println!();
    println!("  9AIHub v{version} — one local endpoint for every AI coding tool");
    println!();
    println!("  Endpoint   {base}");
    println!("             Anthropic  POST {base}/v1/messages");
    println!("             OpenAI     POST {base}/v1/chat/completions");
    println!(
        "  API key    {}   (proxy key for AI tools; full key: 9aihub key --show)",
        mask(&handle.api_key)
    );
    if enabled.is_empty() {
        println!("  Accounts   none yet");
    } else {
        println!(
            "  Accounts   {} enabled ({})",
            accounts.iter().filter(|a| a.enabled).count(),
            enabled.join(", ")
        );
    }
    if ui {
        println!("  Dashboard  {base}/   (sign in with the admin token: 9aihub key --show)");
        println!("             read-only link for a phone or another machine: 9aihub share");
    } else {
        println!(
            "  Dashboard  open the 9AIHub desktop app (or set {}=<dist dir>)",
            hub_server::UI_DIR_ENV
        );
    }
    println!("  Config     {}", paths.config_file.display());
    println!();
    println!("  Next steps");
    let mut step = 1;
    if enabled.is_empty() {
        println!("    {step}. echo $ANTHROPIC_API_KEY | 9aihub add-key anthropic   (or openai, gemini, openrouter, deepseek)");
        step += 1;
    }
    println!("    {step}. 9aihub connect claude-code   (or codex, opencode, cline, cursor)");
    step += 1;
    println!("    {step}. use your tool as usual — `9aihub status` shows usage and savings");
    println!();
    println!("  Press Ctrl-C to stop.");
    println!();
    let _ = std::io::stdout().flush();
    handle.run_until_signal().await;
    Ok(())
}

async fn serve_server_banner(paths: &Paths, handle: hub_server::ServerHandle) -> Result<()> {
    let version = env!("CARGO_PKG_VERSION");
    let st = handle.state().clone();
    let public = st
        .server_mode()
        .map(|m| m.public_url.clone())
        .unwrap_or_default();
    let owner = st.store.owner().ok().flatten();
    println!();
    println!("  9AIHub v{version} — server mode (company API hub)");
    println!();
    println!(
        "  Listening  {}   (put a TLS reverse proxy in front)",
        handle.addr
    );
    println!("  Public URL {public}");
    println!("             OpenAI     {public}/v1/chat/completions");
    println!("             Anthropic  {public}/v1/messages");
    println!(
        "  Secrets    {} ({})",
        st.secrets.backend(),
        paths.secrets_file.display()
    );
    match owner {
        Some(o) => println!("  Owner      {}", o.username),
        None => {
            println!("  Owner      none yet. Create it on this server:");
            println!("               9aihub user add <name> --owner");
            println!(
                "             (Docker: docker compose exec 9aihub 9aihub user add <name> --owner)"
            );
        }
    }
    println!("  Dashboard  {public}/   (owner: providers, users, keys; everyone else: own usage)");
    println!("  Keys       9aihub key create --user <name> --daily-tokens 500000");
    println!();
    let _ = std::io::stdout().flush();
    handle.run_until_signal().await;
    Ok(())
}

// ------------------------------------------------------------ connect/clients

fn connect(paths: &Paths, client: &str, map: &[String]) -> Result<()> {
    let cfg = load_config(paths)?;
    let mut opts = hub_connect::ConnectOptions::default();
    for m in map {
        let Some((k, v)) = m.split_once('=') else {
            bail!("--map expects SETTING=MODEL, got `{m}`");
        };
        opts.model_overrides
            .insert(k.trim().to_string(), v.trim().to_string());
    }
    match hub_connect::connect_with(&Env::from_system(), client, &hub_endpoint(&cfg), &opts) {
        Ok(r) => {
            println!("{}", r.message);
            for f in &r.changed_files {
                println!("  changed  {f}");
            }
            for b in &r.backups {
                println!("  backup   {b}");
            }
            Ok(())
        }
        Err(ConnectError::Manual(name, instructions)) => {
            println!("{name} must be configured manually:\n");
            println!("{instructions}");
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

fn disconnect(client: &str) -> Result<()> {
    match hub_connect::disconnect(&Env::from_system(), client) {
        Ok(r) => {
            println!("{}", r.message);
            for f in &r.changed_files {
                println!("  changed  {f}");
            }
            Ok(())
        }
        Err(ConnectError::Manual(name, instructions)) => {
            println!("{name} is configured manually. {instructions}");
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

fn list_clients(paths: &Paths) -> Result<()> {
    let cfg = load_config(paths)?;
    let list = hub_connect::clients(&Env::from_system(), &hub_endpoint(&cfg));
    println!(
        "{:<13} {:<10} {:<10} {:<7} CONFIG",
        "CLIENT", "DETECTED", "CONNECTED", "MODE"
    );
    for c in list {
        println!(
            "{:<13} {:<10} {:<10} {:<7} {}",
            c.id,
            if c.detected { "yes" } else { "no" },
            if c.connected { "yes" } else { "no" },
            c.mode,
            c.config_path.unwrap_or_else(|| "-".into())
        );
    }
    println!("\nConnect one with `9aihub connect <client>`.");
    Ok(())
}

// ------------------------------------------------------------------- status

async fn status(paths: &Paths) -> Result<()> {
    let cfg = load_config(paths)?;
    if server_mode(&cfg) {
        println!(
            "This hub runs in server mode: see usage on the dashboard (signed in as the owner), \
             `9aihub key list` for per-key usage, and `9aihub healthcheck` for liveness."
        );
        return Ok(());
    }
    if !server_running(&cfg).await {
        println!(
            "9AIHub is not running at {}. Start it with `9aihub serve`.",
            local_base_url(&cfg)
        );
        return Ok(());
    }
    let s = admin(&cfg, reqwest::Method::GET, "/api/status", None).await?;
    let t = admin(&cfg, reqwest::Method::GET, "/api/stats?range=today", None).await?;
    let st = &t["stats"];
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let u = |v: &Value| v.as_u64().unwrap_or(0);
    println!(
        "9AIHub v{} running at {}",
        s["version"].as_str().unwrap_or("?"),
        s["base_url"].as_str().unwrap_or("?")
    );
    println!(
        "  uptime {}s · default profile hub/{} · squeeze {} · secrets in {}",
        u(&s["uptime_s"]),
        s["default_profile"].as_str().unwrap_or("?"),
        if s["squeeze_enabled"].as_bool().unwrap_or(false) {
            "on"
        } else {
            "off"
        },
        s["secrets_backend"].as_str().unwrap_or("?")
    );
    println!("Today");
    println!(
        "  requests {} ({} errors) · avg latency {:.0} ms",
        u(&st["requests"]),
        u(&st["errors"]),
        f(&st["avg_latency_ms"])
    );
    println!(
        "  tokens in {} / out {} · cost ${:.4}",
        u(&st["input_tokens"]),
        u(&st["output_tokens"]),
        f(&st["cost_usd"])
    );
    println!(
        "  squeeze saved {} tokens (≈ ${:.4})",
        u(&st["saved_tokens"]),
        f(&st["saved_usd"])
    );
    if let Some(bp) = st["by_provider"].as_array().filter(|a| !a.is_empty()) {
        println!("By provider");
        for p in bp {
            println!(
                "  {:<12} {:>5} req  {:>3} err  ${:.4}",
                p["provider"].as_str().unwrap_or("?"),
                u(&p["requests"]),
                u(&p["errors"]),
                f(&p["cost_usd"])
            );
        }
    }
    Ok(())
}

fn key_lines(cfg: &Config, show: bool) -> Vec<String> {
    let v = |k: &str| if show { k.to_string() } else { mask(k) };
    let mut out = vec![
        format!(
            "API key (proxy, for AI tools on /v1):      {}",
            v(&cfg.api_key)
        ),
        format!(
            "Admin token (dashboard and CLI, /api only): {}",
            v(&cfg.admin_token)
        ),
    ];
    if !show {
        out.push("(use --show to print the full values; never paste the admin token into a tool's settings)".into());
    }
    out
}

fn key(paths: &Paths, show: bool) -> Result<()> {
    let cfg = load_config(paths)?;
    for line in key_lines(&cfg, show) {
        println!("{line}");
    }
    Ok(())
}

// ------------------------------------------------------------------ add-key

fn read_secret(provider_name: &str) -> Result<String> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprintln!(
            "Paste your {provider_name} API key and press Enter.\n\
             (Input is visible; to avoid that, pipe it: echo $KEY | 9aihub add-key <provider>)"
        );
        eprint!("> ");
        let _ = std::io::stderr().flush();
    }
    let mut line = String::new();
    stdin.lock().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

async fn add_key(
    paths: &Paths,
    provider_id: &str,
    label: Option<String>,
    base_url: Option<String>,
) -> Result<()> {
    let cfg = load_config(paths)?;
    let reg = registry(paths);
    let Some(provider) = reg.get(provider_id) else {
        let ids: Vec<&str> = reg
            .providers()
            .filter(|p| !p.is_bridge())
            .map(|p| p.id.as_str())
            .collect();
        bail!(
            "unknown provider '{provider_id}'. Known: {}",
            ids.join(", ")
        );
    };
    if provider.is_bridge() {
        bail!(
            "{} is a CLI bridge and takes no key: run `9aihub bridge enable {provider_id}`",
            provider.name
        );
    }
    let keyless = provider.auth == AuthKind::None;
    let key = if keyless && std::io::stdin().is_terminal() {
        String::new()
    } else {
        read_secret(&provider.name)?
    };
    if !keyless && key.is_empty() {
        bail!("no API key given");
    }
    if !server_mode(&cfg) && server_running(&cfg).await {
        let mut body = json!({});
        if let Some(l) = &label {
            body["label"] = json!(l);
        }
        if !key.is_empty() {
            body["api_key"] = json!(key);
        }
        if let Some(b) = &base_url {
            body["base_url"] = json!(b);
        }
        let acc = admin(
            &cfg,
            reqwest::Method::POST,
            &format!("/api/providers/{}/accounts", provider.id),
            Some(body),
        )
        .await?;
        println!(
            "Added {} account '{}' ({}) via the running server.",
            provider.name,
            acc["label"].as_str().unwrap_or("?"),
            acc["id"].as_str().unwrap_or("?")
        );
        let id = acc["id"].as_str().unwrap_or_default().to_string();
        if !id.is_empty() {
            match admin(
                &cfg,
                reqwest::Method::POST,
                &format!("/api/accounts/{id}/test"),
                Some(json!({})),
            )
            .await
            {
                Ok(t) if t["ok"].as_bool() == Some(true) => println!(
                    "Test call to {} succeeded in {} ms.",
                    t["model"].as_str().unwrap_or("?"),
                    t["latency_ms"].as_u64().unwrap_or(0)
                ),
                Ok(t) => println!(
                    "Warning: test call to {} failed: {}",
                    t["model"].as_str().unwrap_or("?"),
                    t["error"].as_str().unwrap_or("unknown error")
                ),
                Err(e) => println!("Warning: could not test the key: {e:#}"),
            }
        }
        return Ok(());
    }
    // Offline (or server mode): write directly to the store + secret store.
    let store = Store::open(&paths.db_file)?;
    let secrets = SecretStore::open(paths)?;
    if server_mode(&cfg) && !secrets.is_encrypted() {
        bail!(
            "server mode keeps provider keys encrypted: run this with {} or {} set \
             (as the hub has them), or add the key in the dashboard",
            hub_store::SECRETS_KEY_ENV,
            hub_store::SECRETS_KEY_FILE_ENV
        );
    }
    let existing = store
        .list_accounts()?
        .iter()
        .filter(|a| a.provider == provider.id)
        .count();
    let id = {
        let u = uuid::Uuid::new_v4().simple().to_string();
        format!("acc_{}", &u[..12])
    };
    let acc = Account {
        id: id.clone(),
        provider: provider.id.clone(),
        label: label.unwrap_or_else(|| {
            if existing == 0 {
                provider.name.clone()
            } else {
                format!("{} #{}", provider.name, existing + 1)
            }
        }),
        enabled: true,
        base_url: base_url
            .map(|b| b.trim().trim_end_matches('/').to_string())
            .filter(|b| !b.is_empty()),
        created_at_ms: now_ms(),
    };
    if let Some(b) = &acc.base_url {
        if !(b.starts_with("http://") || b.starts_with("https://")) {
            bail!("--base-url must start with http:// or https://");
        }
    }
    if !key.is_empty() {
        secrets.set(&id, &key)?;
    }
    store.insert_account(&acc)?;
    println!(
        "Added {} account '{}' ({id}); key stored in the {} backend. It is used the next time 9AIHub starts (or add keys in the dashboard to use them at once).",
        provider.name,
        acc.label,
        secrets.backend()
    );
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- providers

async fn providers(paths: &Paths) -> Result<()> {
    let reg = registry(paths);
    let accounts = Store::open(&paths.db_file)
        .and_then(|s| s.list_accounts())
        .unwrap_or_default();
    for p in reg.providers().filter(|p| !p.is_bridge()) {
        let auth = match &p.auth {
            AuthKind::None => "no key",
            _ => "API key",
        };
        println!(
            "{:<11} {:<22} {:<6} {:<7} {} models{}",
            p.id,
            p.name,
            p.tier,
            auth,
            p.models.len(),
            if p.open_catalog {
                " (open catalog)"
            } else {
                ""
            }
        );
        for a in accounts.iter().filter(|a| a.provider == p.id) {
            println!(
                "            └ {} '{}' {}{}",
                a.id,
                a.label,
                if a.enabled { "enabled" } else { "disabled" },
                a.base_url
                    .as_deref()
                    .map(|b| format!(" base_url={b}"))
                    .unwrap_or_default()
            );
        }
    }
    println!("\nAdd a key: echo $KEY | 9aihub add-key <provider>");
    println!("Subscriptions via official CLIs: 9aihub bridge list");
    Ok(())
}

// ------------------------------------------------------------------- doctor

struct Report {
    problems: usize,
}

impl Report {
    fn ok(&self, msg: impl AsRef<str>) {
        println!("  ok    {}", msg.as_ref());
    }
    fn warn(&self, msg: impl AsRef<str>) {
        println!("  warn  {}", msg.as_ref());
    }
    fn fail(&mut self, msg: impl AsRef<str>) {
        self.problems += 1;
        println!("  FAIL  {}", msg.as_ref());
    }
}

async fn doctor(paths: &Paths, network: bool) -> Result<()> {
    let mut r = Report { problems: 0 };
    println!("9AIHub doctor (v{})", env!("CARGO_PKG_VERSION"));

    println!("Config");
    let cfg = match load_config(paths) {
        Ok(c) => {
            r.ok(format!("config readable: {}", paths.config_file.display()));
            c
        }
        Err(e) => {
            r.fail(format!("{e:#}"));
            println!("\n1 problem found.");
            return Ok(());
        }
    };
    if cfg.api_key.starts_with("sk-hub-") {
        r.ok(format!("proxy API key present ({})", mask(&cfg.api_key)));
    } else {
        r.warn("proxy API key does not look like sk-hub-…");
    }
    if cfg.admin_token.starts_with(hub_store::ADMIN_TOKEN_PREFIX) && cfg.admin_token != cfg.api_key
    {
        r.ok(format!("admin token present ({})", mask(&cfg.admin_token)));
    } else {
        r.warn("admin token missing or equal to the proxy key; delete `admin_token` from the config to regenerate it");
    }
    match Registry::with_overrides(&paths.providers_dir) {
        Ok(_) => r.ok(format!(
            "{} providers loaded",
            registry(paths).providers().count()
        )),
        Err(e) => r.fail(format!("provider override files: {e}")),
    }
    let cs = hub_server::catalog::offline_status(paths, &cfg.catalog);
    if !cs.key_configured {
        r.ok("model catalog: built-in (signed updates not enabled in this build)");
    } else if let Some(e) = &cs.last_error {
        r.warn(format!("model catalog: last update check failed: {e}"));
    } else {
        r.ok(format!(
            "model catalog: {} version {}",
            cs.source, cs.version
        ));
    }

    println!("Server");
    let running = server_running(&cfg).await;
    if running {
        r.ok(format!("9AIHub is running at {}", local_base_url(&cfg)));
    } else {
        let host = if cfg.host == "localhost" {
            "127.0.0.1"
        } else {
            cfg.host.as_str()
        };
        match std::net::TcpListener::bind((host, cfg.port)) {
            Ok(_) => r.ok(format!("port {} is free (server not running)", cfg.port)),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => r.fail(format!(
                "port {} is used by another program; run `9aihub serve --port <n>` or change `port` in the config",
                cfg.port
            )),
            Err(e) => r.fail(format!("cannot bind {host}:{}: {e}", cfg.port)),
        }
    }

    println!("Storage");
    let store = match Store::open(&paths.db_file) {
        Ok(s) => {
            r.ok(format!("database ok: {}", paths.db_file.display()));
            Some(s)
        }
        Err(e) => {
            r.fail(format!("database: {e}"));
            None
        }
    };
    let secrets = SecretStore::new(paths);
    let source = match secrets.backend_source() {
        "recorded" | "probed" => format!(
            "recorded in {}",
            paths
                .secrets_file
                .with_file_name(hub_store::BACKEND_MARKER_FILE)
                .display()
        ),
        "forced" => "NINEAIHUB_SECRETS=file".to_string(),
        _ => "temporary: the recorded OS keychain is unavailable right now".to_string(),
    };
    match (secrets.backend(), secrets.backend_source()) {
        ("keychain", _) => r.ok(format!("secrets backend: OS keychain ({source})")),
        (_, "temporary") => r.warn(format!(
            "secrets backend: file {} ({source}); keys saved now move to the keychain when it is back",
            paths.secrets_file.display()
        )),
        (b, _) => r.ok(format!(
            "secrets backend: {b} {} (0600; {source})",
            paths.secrets_file.display()
        )),
    }

    println!("Accounts");
    let accounts = store
        .as_ref()
        .and_then(|s| s.list_accounts().ok())
        .unwrap_or_default();
    let reg = registry(paths);
    if accounts.is_empty() {
        r.warn("no provider accounts yet: echo $KEY | 9aihub add-key <provider>");
    }
    for a in &accounts {
        let keyless = reg
            .get(&a.provider)
            .map(|p| p.auth == AuthKind::None)
            .unwrap_or(false);
        let has_secret = matches!(secrets.get(&a.id), Ok(Some(_)));
        let name = format!("{} '{}' ({})", a.provider, a.label, a.id);
        if reg.get(&a.provider).is_none() {
            r.fail(format!("{name}: unknown provider"));
        } else if !a.enabled {
            r.warn(format!("{name}: disabled"));
        } else if !keyless && !has_secret {
            r.fail(format!("{name}: no API key stored"));
        } else if network {
            if !running {
                r.warn(format!("{name}: start the server to run a network test"));
                continue;
            }
            match admin(
                &cfg,
                reqwest::Method::POST,
                &format!("/api/accounts/{}/test", a.id),
                Some(json!({})),
            )
            .await
            {
                Ok(t) if t["ok"].as_bool() == Some(true) => r.ok(format!(
                    "{name}: test call to {} ok ({} ms)",
                    t["model"].as_str().unwrap_or("?"),
                    t["latency_ms"].as_u64().unwrap_or(0)
                )),
                Ok(t) => r.fail(format!(
                    "{name}: test call to {} failed: {}",
                    t["model"].as_str().unwrap_or("?"),
                    t["error"].as_str().unwrap_or("?")
                )),
                Err(e) => r.fail(format!("{name}: {e:#}")),
            }
        } else {
            r.ok(format!("{name}: enabled"));
        }
    }

    println!("Clients");
    for c in hub_connect::clients(&Env::from_system(), &hub_endpoint(&cfg)) {
        let state = match (c.detected, c.connected, c.mode.as_str()) {
            (_, true, _) => "connected".to_string(),
            (true, false, "manual") => "detected (manual setup: see `9aihub connect`)".into(),
            (true, false, _) => format!("detected, not connected → 9aihub connect {}", c.id),
            (false, _, _) => "not detected".into(),
        };
        r.ok(format!("{:<12} {state}", c.id));
    }

    println!();
    match r.problems {
        0 => println!("No problems found."),
        1 => println!("1 problem found."),
        n => println!("{n} problems found."),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
        let c = Cli::try_parse_from(["9aihub", "serve", "--port", "0"]).expect("parse");
        assert!(matches!(c.cmd, Some(Cmd::Serve { port: Some(0), .. })));
        let c = Cli::try_parse_from(["9aihub"]).expect("parse");
        assert!(c.cmd.is_none());
        let c = Cli::try_parse_from(["9aihub", "share", "--tunnel", "cloudflare"]).expect("parse");
        assert!(matches!(
            c.cmd,
            Some(Cmd::Share {
                tunnel: Some(share::Tunnel::Cloudflare),
                revoke: false,
                ..
            })
        ));
        let c = Cli::try_parse_from(["9aihub", "share", "--revoke"]).expect("parse");
        assert!(matches!(c.cmd, Some(Cmd::Share { revoke: true, .. })));
        assert!(Cli::try_parse_from(["9aihub", "share", "--tunnel", "ngrok"]).is_err());
        // ADR-015.
        let c = Cli::try_parse_from(["9aihub", "guard", "resume", "3f2a9c1e8b7d"]).expect("parse");
        assert!(matches!(
            c.cmd,
            Some(Cmd::Guard {
                cmd: guard::GuardCmd::Resume { .. }
            })
        ));
        assert!(Cli::try_parse_from(["9aihub", "guard", "list"]).is_ok());
        // ADR-016.
        let c = Cli::try_parse_from([
            "9aihub",
            "prove",
            "run",
            "--models",
            "openai/a,groq/b",
            "--tasks",
            "5",
            "--max-usd",
            "5",
            "--dry-run",
        ])
        .expect("parse");
        match c.cmd {
            Some(Cmd::Prove {
                cmd:
                    prove::ProveCmd::Run {
                        models,
                        budget_usd,
                        dry_run,
                        yes,
                        ..
                    },
            }) => {
                assert_eq!(models, vec!["openai/a", "groq/b"]);
                assert_eq!(budget_usd, Some(5.0));
                assert!(dry_run && !yes);
            }
            _ => panic!("prove run"),
        }
        assert!(
            Cli::try_parse_from(["9aihub", "prove", "scan", "--limit", "30", "--json"]).is_ok()
        );
        assert!(Cli::try_parse_from(["9aihub", "prove", "report", "--json"]).is_ok());
        assert!(Cli::try_parse_from(["9aihub", "prove", "run"]).is_err());
        let c = Cli::try_parse_from([
            "9aihub",
            "key",
            "create",
            "--session-tokens",
            "5000000",
            "--session-usd",
            "5",
        ])
        .expect("parse");
        assert!(matches!(c.cmd, Some(Cmd::Key { cmd: Some(_), .. })));
        let c =
            Cli::try_parse_from(["9aihub", "add-key", "openai", "--label", "work"]).expect("parse");
        assert!(matches!(c.cmd, Some(Cmd::AddKey { .. })));
        // ADR-008 commands; `key --show` keeps working.
        let c = Cli::try_parse_from(["9aihub", "key", "--show"]).expect("parse");
        assert!(matches!(
            c.cmd,
            Some(Cmd::Key {
                show: true,
                cmd: None
            })
        ));
        let c = Cli::try_parse_from([
            "9aihub",
            "key",
            "create",
            "--user",
            "bob",
            "--daily-tokens",
            "1000000",
            "--monthly-tokens",
            "20000000",
            "--rpm",
            "30",
            "--models",
            "hub/*,openai/*",
            "--expires",
            "30d",
        ])
        .expect("parse");
        match c.cmd {
            Some(Cmd::Key {
                cmd: Some(remote::KeyCmd::Create(a)),
                ..
            }) => {
                assert_eq!(a.models, vec!["hub/*", "openai/*"]);
                assert_eq!(a.daily_tokens, Some(1_000_000));
            }
            _ => panic!("key create"),
        }
        for args in [
            vec!["9aihub", "key", "list"],
            vec!["9aihub", "key", "revoke", "key_1"],
            vec!["9aihub", "user", "add", "bob"],
            vec!["9aihub", "user", "add", "boss", "--owner"],
            vec!["9aihub", "user", "list"],
            vec!["9aihub", "user", "disable", "bob"],
            vec!["9aihub", "user", "delete", "bob"],
            vec!["9aihub", "user", "reset-password", "owner", "--reset-totp"],
            vec![
                "9aihub",
                "public",
                "setup",
                "--zone",
                "example.com",
                "--subdomain",
                "hub",
            ],
            vec!["9aihub", "public", "setup", "--quick"],
            vec!["9aihub", "public", "status"],
            vec!["9aihub", "public", "stop", "--teardown"],
        ] {
            Cli::try_parse_from(&args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        }
    }

    #[test]
    fn key_prints_both_values_labelled() {
        let cfg = Config {
            api_key: "sk-hub-proxyproxyproxyproxy1234".into(),
            admin_token: "sk-hub-admin-adminadminadmin5678".into(),
            ..Config::default()
        };
        let shown = key_lines(&cfg, true).join("\n");
        assert!(shown.contains("API key (proxy") && shown.contains(&cfg.api_key));
        assert!(shown.contains("Admin token") && shown.contains(&cfg.admin_token));
        let masked = key_lines(&cfg, false).join("\n");
        assert!(!masked.contains(&cfg.api_key) && !masked.contains(&cfg.admin_token));
        assert!(masked.contains("--show"));
    }

    #[test]
    fn base_url_from_config() {
        let mut cfg = Config::default();
        assert_eq!(local_base_url(&cfg), "http://127.0.0.1:31391");
        cfg.host = "0.0.0.0".into();
        assert_eq!(local_base_url(&cfg), "http://127.0.0.1:31391");
    }
}
