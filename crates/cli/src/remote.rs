//! `9aihub user …`, `9aihub key create|list|revoke` and `9aihub public …`
//! (ADR-008).
//!
//! Users and keys are changed directly in the SQLite database, so they work
//! whether or not the hub is running (the server reads both per request, so a
//! revocation applies immediately). `user reset-password owner` is the
//! recovery path for a locked-out owner. `public …` drives the running hub's
//! admin API, because the hub itself supervises `cloudflared`.

use std::io::{BufRead, IsTerminal, Write};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};
use hub_store::{ApiKey, AuditEntry, KeyLimits, Paths, Store, UserRole};
use serde_json::{json, Value};

use crate::{admin, load_config, local_base_url, server_running};

#[derive(Subcommand)]
pub enum UserCmd {
    /// Create a dashboard account (prompts for the password)
    Add {
        username: String,
        /// Make this the owner (admin) account; only one owner can exist
        #[arg(long)]
        owner: bool,
        /// Read the password from stdin instead of prompting
        #[arg(long)]
        password_stdin: bool,
    },
    /// List accounts
    List,
    /// Disable an account (ends its sessions; its keys stop working)
    Disable { username: String },
    /// Re-enable an account
    Enable { username: String },
    /// Delete an account with its sessions and keys
    Delete { username: String },
    /// Set a new password, clear the lockout and end all sessions
    /// (recovery: `9aihub user reset-password owner`)
    ResetPassword {
        username: String,
        /// Also turn off two-factor sign-in (lost authenticator)
        #[arg(long)]
        reset_totp: bool,
        #[arg(long)]
        password_stdin: bool,
    },
}

#[derive(Subcommand)]
pub enum KeyCmd {
    /// Create a hub-issued /v1 key (`sk-hub-u-…`; printed once)
    Create(KeyCreate),
    /// List hub-issued keys with today's and this month's usage
    List,
    /// Revoke a key (by id or name); takes effect on the next request
    Revoke { key: String },
}

#[derive(Args)]
pub struct KeyCreate {
    /// Display name (default: the user's name or "key")
    #[arg(long)]
    pub name: Option<String>,
    /// Owning account (omit for a standalone key)
    #[arg(long)]
    pub user: Option<String>,
    /// Input + output tokens per day
    #[arg(long)]
    pub daily_tokens: Option<u64>,
    /// Input + output tokens per calendar month
    #[arg(long)]
    pub monthly_tokens: Option<u64>,
    /// USD per day
    #[arg(long)]
    pub daily_usd: Option<f64>,
    /// USD per calendar month
    #[arg(long)]
    pub monthly_usd: Option<f64>,
    /// Requests per minute
    #[arg(long)]
    pub rpm: Option<u32>,
    /// Runaway Guard: tokens per agent session (replaces `[guard] session_tokens`)
    #[arg(long)]
    pub session_tokens: Option<u64>,
    /// Runaway Guard: USD per agent session (replaces `[guard] session_usd`)
    #[arg(long)]
    pub session_usd: Option<f64>,
    /// Allowed model/profile globs, comma-separated or repeated (e.g. 'hub/*')
    #[arg(long = "models", value_delimiter = ',')]
    pub models: Vec<String>,
    /// Expiry: 30d, 12h, 2w, 90m or `never`
    #[arg(long)]
    pub expires: Option<String>,
}

#[derive(Subcommand)]
pub enum PublicCmd {
    /// Expose the hub: named tunnel on your Cloudflare domain, or `--quick`
    Setup {
        /// Random *.trycloudflare.com URL instead of your own domain
        #[arg(long)]
        quick: bool,
        /// Zone (domain) name, e.g. example.com (asked when several)
        #[arg(long)]
        zone: Option<String>,
        /// Subdomain, e.g. `hub` for hub.example.com
        #[arg(long, default_value = "hub")]
        subdomain: String,
        /// Read the Cloudflare API token from stdin
        #[arg(long)]
        token_stdin: bool,
        /// Owner username to create if none exists
        #[arg(long)]
        owner: Option<String>,
        /// Also accept the local proxy key on the public host (not recommended)
        #[arg(long)]
        allow_owner_key: bool,
    },
    /// Show public access state
    Status,
    /// Stop public access now (the public host name stops working)
    Stop {
        /// Also delete the Cloudflare DNS record and tunnel
        #[arg(long)]
        teardown: bool,
        /// Also remove the stored Cloudflare API token
        #[arg(long)]
        forget_token: bool,
    },
}

fn open_store(paths: &Paths) -> Result<Store> {
    paths.ensure_dirs()?;
    Store::open(&paths.db_file).with_context(|| format!("cannot open {}", paths.db_file.display()))
}

fn audit(store: &Store, action: &str, target: Option<&str>) {
    let _ = store.insert_audit(&AuditEntry {
        ts_ms: now_ms(),
        actor: "cli".into(),
        ip: None,
        action: action.into(),
        target: target.map(str::to_string),
        detail: None,
        ok: true,
        id: 0,
    });
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Read one line without echo on a Unix terminal (`stty -echo`).
fn read_hidden(prompt: &str) -> Result<String> {
    let stdin = std::io::stdin();
    let tty = stdin.is_terminal();
    if tty {
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
    }
    #[cfg(unix)]
    let echo_off = tty
        && std::process::Command::new("stty")
            .arg("-echo")
            .stdin(std::process::Stdio::inherit())
            .status()
            .is_ok_and(|s| s.success());
    let mut line = String::new();
    let res = stdin.lock().read_line(&mut line);
    #[cfg(unix)]
    if echo_off {
        let _ = std::process::Command::new("stty")
            .arg("echo")
            .stdin(std::process::Stdio::inherit())
            .status();
        eprintln!();
    }
    res.context("cannot read from stdin")?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn read_new_password(from_stdin: bool) -> Result<String> {
    if from_stdin || !std::io::stdin().is_terminal() {
        let p = read_hidden("")?;
        hub_server::crypto::check_password(&p).map_err(anyhow::Error::msg)?;
        return Ok(p);
    }
    let p = read_hidden("New password: ")?;
    hub_server::crypto::check_password(&p).map_err(anyhow::Error::msg)?;
    let again = read_hidden("Repeat password: ")?;
    if p != again {
        bail!("passwords do not match");
    }
    Ok(p)
}

pub fn user(paths: &Paths, cmd: UserCmd) -> Result<()> {
    let store = open_store(paths)?;
    match cmd {
        UserCmd::Add {
            username,
            owner,
            password_stdin,
        } => {
            hub_server::check_username(&username).map_err(anyhow::Error::msg)?;
            let role = if owner {
                UserRole::Owner
            } else {
                UserRole::User
            };
            if owner && store.owner()?.is_some() {
                bail!("an owner account already exists (`9aihub user list`)");
            }
            let pw = read_new_password(password_stdin)?;
            let u = hub_server::create_user(&store, &username, &pw, role)
                .map_err(anyhow::Error::msg)?;
            audit(&store, "user.create", Some(&u.id));
            println!("Created {} '{}' ({}).", role.as_str(), u.username, u.id);
        }
        UserCmd::List => {
            let users = store.list_users()?;
            if users.is_empty() {
                println!(
                    "No accounts yet. Create the owner with `9aihub user add <name> --owner`."
                );
            }
            let keys = store.list_keys(None)?;
            for u in users {
                let n = keys
                    .iter()
                    .filter(|k| k.user_id.as_deref() == Some(&u.id) && k.revoked_at_ms.is_none())
                    .count();
                let mut flags = Vec::new();
                if u.disabled {
                    flags.push("disabled");
                }
                if u.totp_enabled {
                    flags.push("2FA");
                }
                if u.locked_until_ms > now_ms() {
                    flags.push("locked");
                }
                println!(
                    "  {:<20} {:<6} {:<18} {} key(s) {}",
                    u.username,
                    u.role.as_str(),
                    u.id,
                    n,
                    flags.join(" ")
                );
            }
        }
        UserCmd::Disable { username } => {
            let u = store.find_user(&username)?;
            if u.role == UserRole::Owner {
                bail!("the owner account cannot be disabled");
            }
            store.set_user_disabled(&u.id, true)?;
            audit(&store, "user.update", Some(&u.id));
            println!(
                "Disabled '{}': sessions ended, keys stop working now.",
                u.username
            );
        }
        UserCmd::Enable { username } => {
            let u = store.find_user(&username)?;
            store.set_user_disabled(&u.id, false)?;
            audit(&store, "user.update", Some(&u.id));
            println!("Enabled '{}'.", u.username);
        }
        UserCmd::Delete { username } => {
            let u = store.find_user(&username)?;
            if u.role == UserRole::Owner {
                bail!("the owner account cannot be deleted");
            }
            store.delete_user(&u.id)?;
            let _ = hub_store::SecretStore::new(paths).delete(&hub_server::totp_secret_id(&u.id));
            audit(&store, "user.delete", Some(&u.id));
            println!("Deleted '{}' with its sessions and keys.", u.username);
        }
        UserCmd::ResetPassword {
            username,
            reset_totp,
            password_stdin,
        } => {
            let u = if username == "owner" {
                match store.find_user("owner") {
                    Ok(u) => u,
                    Err(_) => store
                        .owner()?
                        .context("no owner account exists (`9aihub user add <name> --owner`)")?,
                }
            } else {
                store.find_user(&username)?
            };
            let pw = read_new_password(password_stdin)?;
            hub_server::reset_password(&store, &u.id, &pw).map_err(anyhow::Error::msg)?;
            if reset_totp {
                store.set_totp_enabled(&u.id, false)?;
                let _ =
                    hub_store::SecretStore::new(paths).delete(&hub_server::totp_secret_id(&u.id));
            }
            audit(&store, "user.reset-password", Some(&u.id));
            println!(
                "New password set for '{}'; lockout cleared and every session ended{}.",
                u.username,
                if reset_totp {
                    "; two-factor sign-in turned off"
                } else {
                    ""
                }
            );
        }
    }
    Ok(())
}

/// `30d`, `12h`, `2w`, `90m` → milliseconds; `never`/`none` → None.
pub fn parse_duration_ms(s: &str) -> Result<Option<i64>> {
    let s = s.trim().to_ascii_lowercase();
    if s == "never" || s == "none" || s.is_empty() {
        return Ok(None);
    }
    let (num, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
    let n: i64 = num
        .parse()
        .with_context(|| format!("invalid duration '{s}'"))?;
    let ms = match unit {
        "m" | "min" => 60_000,
        "h" => 3_600_000,
        "d" | "" => 86_400_000,
        "w" => 7 * 86_400_000,
        _ => bail!("invalid duration unit in '{s}' (use m, h, d or w)"),
    };
    if n <= 0 {
        bail!("duration must be positive");
    }
    Ok(Some(n * ms))
}

pub fn key(paths: &Paths, cmd: KeyCmd) -> Result<()> {
    let store = open_store(paths)?;
    match cmd {
        KeyCmd::Create(a) => {
            let user = match &a.user {
                Some(u) => Some(store.find_user(u)?),
                None => None,
            };
            let name = a
                .name
                .clone()
                .or_else(|| user.as_ref().map(|u| u.username.clone()))
                .unwrap_or_else(|| "key".into());
            let expires = match &a.expires {
                Some(e) => parse_duration_ms(e)?.map(|d| now_ms() + d),
                None => None,
            };
            let (token, hash, prefix) = hub_server::generate_hub_key();
            let key = ApiKey {
                id: format!("key_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
                name,
                user_id: user.as_ref().map(|u| u.id.clone()),
                prefix,
                limits: KeyLimits {
                    daily_tokens: a.daily_tokens.filter(|v| *v > 0),
                    monthly_tokens: a.monthly_tokens.filter(|v| *v > 0),
                    daily_usd: a.daily_usd.filter(|v| *v > 0.0),
                    monthly_usd: a.monthly_usd.filter(|v| *v > 0.0),
                    rpm: a.rpm.filter(|v| *v > 0),
                    models: a
                        .models
                        .iter()
                        .map(|m| m.trim().to_string())
                        .filter(|m| !m.is_empty())
                        .collect(),
                    session_tokens: a.session_tokens.filter(|v| *v > 0),
                    session_usd: a.session_usd.filter(|v| *v > 0.0),
                },
                expires_at_ms: expires,
                revoked_at_ms: None,
                created_at_ms: now_ms(),
                last_used_ms: None,
            };
            store.insert_key(&key, &hash)?;
            audit(&store, "key.create", Some(&key.id));
            println!(
                "Created key {} ('{}'). It is shown only once:",
                key.id, key.name
            );
            println!();
            println!("  {token}");
            println!();
            println!("{}", describe_limits(&key.limits, key.expires_at_ms));
        }
        KeyCmd::List => {
            let keys = store.list_keys(None)?;
            if keys.is_empty() {
                println!("No hub-issued keys. Create one with `9aihub key create --user <name>`.");
                return Ok(());
            }
            let users: std::collections::HashMap<String, String> = store
                .list_users()?
                .into_iter()
                .map(|u| (u.id, u.username))
                .collect();
            let today = jiff_today();
            let month = format!("{}-01", &today[..7]);
            let d = store.key_usage_since_day(&today)?;
            let m = store.key_usage_since_day(&month)?;
            for k in keys {
                let state = if k.revoked_at_ms.is_some() {
                    "revoked"
                } else if k.expires_at_ms.is_some_and(|e| e <= now_ms()) {
                    "expired"
                } else {
                    "active"
                };
                let du = d.get(&k.id).copied().unwrap_or_default();
                let mu = m.get(&k.id).copied().unwrap_or_default();
                println!(
                    "  {:<17} {:<16} {:<10} {:<7} {}…  today {} tok ${:.4} · month {} tok ${:.4}",
                    k.id,
                    k.name,
                    k.user_id
                        .as_ref()
                        .and_then(|u| users.get(u))
                        .map(String::as_str)
                        .unwrap_or("-"),
                    state,
                    k.prefix,
                    du.tokens(),
                    du.cost_usd,
                    mu.tokens(),
                    mu.cost_usd
                );
                println!("      {}", describe_limits(&k.limits, k.expires_at_ms));
            }
        }
        KeyCmd::Revoke { key } => {
            let keys = store.list_keys(None)?;
            let matches: Vec<&ApiKey> = keys
                .iter()
                .filter(|k| k.id == key || k.name == key)
                .collect();
            let k = match matches.as_slice() {
                [k] => *k,
                [] => bail!("no key '{key}' (`9aihub key list`)"),
                _ => bail!("several keys are named '{key}'; use the id"),
            };
            store.revoke_key(&k.id, now_ms())?;
            audit(&store, "key.revoke", Some(&k.id));
            println!(
                "Revoked {} ('{}'); it stops working on the next request.",
                k.id, k.name
            );
        }
    }
    Ok(())
}

fn jiff_today() -> String {
    // Local date without pulling jiff into the CLI: `date` semantics via the store.
    hub_store::analytics::window_start(1).to_string()
}

fn describe_limits(l: &KeyLimits, expires: Option<i64>) -> String {
    let mut parts = Vec::new();
    if let Some(v) = l.daily_tokens {
        parts.push(format!("{v} tokens/day"));
    }
    if let Some(v) = l.monthly_tokens {
        parts.push(format!("{v} tokens/month"));
    }
    if let Some(v) = l.daily_usd {
        parts.push(format!("${v}/day"));
    }
    if let Some(v) = l.monthly_usd {
        parts.push(format!("${v}/month"));
    }
    if let Some(v) = l.rpm {
        parts.push(format!("{v} req/min"));
    }
    if !l.models.is_empty() {
        parts.push(format!("models {}", l.models.join(",")));
    }
    if let Some(v) = l.session_tokens {
        parts.push(format!("{v} tokens/session"));
    }
    if let Some(v) = l.session_usd {
        parts.push(format!("${v}/session"));
    }
    if let Some(e) = expires {
        let days = (e - now_ms()) as f64 / 86_400_000.0;
        parts.push(format!("expires in {days:.1} days"));
    }
    if parts.is_empty() {
        "limits: none".into()
    } else {
        format!("limits: {}", parts.join(" · "))
    }
}

// ------------------------------------------------------------------ public

async fn running_cfg(paths: &Paths) -> Result<hub_store::Config> {
    let cfg = load_config(paths)?;
    if !server_running(&cfg).await {
        bail!(
            "9AIHub is not running at {}. Start it first (`9aihub serve`); the hub runs cloudflared itself",
            local_base_url(&cfg)
        );
    }
    Ok(cfg)
}

fn print_public(v: &Value) {
    let on = v["enabled"].as_bool().unwrap_or(false);
    println!("Public access: {}", if on { "ON" } else { "off" });
    let mode = v["mode"].as_str().unwrap_or("named");
    if let Some(h) = v["hostname"].as_str() {
        println!("  Hostname      https://{h}");
    }
    if let Some(u) = v["tunnel"]["url"].as_str() {
        if mode == "quick" {
            println!("  Quick URL     {u}");
        }
    }
    println!("  Mode          {mode}");
    println!(
        "  cloudflared   {} ({})",
        v["tunnel"]["state"].as_str().unwrap_or("stopped"),
        v["cloudflared"].as_str().unwrap_or("not installed")
    );
    if let Some(m) = v["tunnel"]["message"].as_str() {
        println!("  {m}");
    }
    println!(
        "  Owner         {}",
        v["owner"]
            .as_str()
            .unwrap_or("(none: create one with `9aihub user add <name> --owner`)")
    );
    println!(
        "  Proxy key on the public host: {}",
        if v["allow_owner_key"].as_bool().unwrap_or(false) {
            "allowed"
        } else {
            "refused (hub keys only)"
        }
    );
    println!(
        "  Cloudflare API token stored: {}",
        if v["has_api_token"].as_bool().unwrap_or(false) {
            "yes"
        } else {
            "no"
        }
    );
}

async fn ensure_owner(paths: &Paths, owner: Option<&str>) -> Result<Option<Value>> {
    let store = open_store(paths)?;
    if store.owner()?.is_some() {
        return Ok(None);
    }
    let name = match owner {
        Some(n) => n.to_string(),
        None => {
            if !std::io::stdin().is_terminal() {
                bail!("no owner account exists: pass --owner <name> (password from stdin)");
            }
            eprintln!(
                "Nothing on the public host works without signing in. Create the owner account."
            );
            read_hidden("Owner username: ")?
        }
    };
    hub_server::check_username(&name).map_err(anyhow::Error::msg)?;
    let pw = read_new_password(!std::io::stdin().is_terminal())?;
    Ok(Some(json!({"username": name, "password": pw})))
}

pub async fn public(paths: &Paths, cmd: PublicCmd) -> Result<()> {
    match cmd {
        PublicCmd::Status => {
            let cfg = running_cfg(paths).await?;
            let v = admin(&cfg, reqwest::Method::GET, "/api/public", None).await?;
            print_public(&v);
        }
        PublicCmd::Stop {
            teardown,
            forget_token,
        } => {
            let cfg = running_cfg(paths).await?;
            let v = admin(
                &cfg,
                reqwest::Method::POST,
                "/api/public/stop",
                Some(json!({"teardown": teardown})),
            )
            .await?;
            if forget_token {
                admin(&cfg, reqwest::Method::DELETE, "/api/public/token", None).await?;
            }
            println!("Public access stopped: the public host name is refused from now on.");
            if let Some(errs) = v["teardown_errors"].as_array().filter(|e| !e.is_empty()) {
                for e in errs {
                    println!("  teardown: {}", e.as_str().unwrap_or(""));
                }
            }
        }
        PublicCmd::Setup {
            quick,
            zone,
            subdomain,
            token_stdin,
            owner,
            allow_owner_key,
        } => {
            let cfg = running_cfg(paths).await?;
            let owner_body = ensure_owner(paths, owner.as_deref()).await?;
            let v = if quick {
                let mut body = json!({});
                if let Some(o) = owner_body {
                    body["owner"] = o;
                }
                admin(&cfg, reqwest::Method::POST, "/api/public/quick", Some(body)).await?
            } else {
                let current = admin(&cfg, reqwest::Method::GET, "/api/public", None).await?;
                let mut token = None;
                if token_stdin || !current["has_api_token"].as_bool().unwrap_or(false) {
                    eprintln!(
                        "Create a Cloudflare API token with: Account > Cloudflare Tunnel > Edit, \
                         Zone > DNS > Edit and Zone > Zone > Read (limit it to one zone)."
                    );
                    let t = read_hidden("Cloudflare API token: ")?;
                    if t.trim().is_empty() {
                        bail!("no token given");
                    }
                    token = Some(t);
                }
                let zones = match &token {
                    Some(t) => {
                        admin(
                            &cfg,
                            reqwest::Method::POST,
                            "/api/public/token",
                            Some(json!({"token": t})),
                        )
                        .await?
                    }
                    None => admin(&cfg, reqwest::Method::GET, "/api/public/zones", None).await?,
                };
                let zones = zones["zones"].as_array().cloned().unwrap_or_default();
                let pick = match &zone {
                    Some(z) => zones
                        .iter()
                        .find(|x| {
                            x["name"]
                                .as_str()
                                .is_some_and(|n| n.eq_ignore_ascii_case(z))
                        })
                        .cloned()
                        .with_context(|| format!("the token cannot see zone '{z}'"))?,
                    None if zones.len() == 1 => zones[0].clone(),
                    None => {
                        let names: Vec<&str> =
                            zones.iter().filter_map(|z| z["name"].as_str()).collect();
                        bail!("choose a zone with --zone ({})", names.join(", "));
                    }
                };
                let mut body = json!({
                    "zone_id": pick["id"],
                    "subdomain": subdomain,
                    "allow_owner_key": allow_owner_key,
                });
                if let Some(o) = owner_body {
                    body["owner"] = o;
                }
                admin(&cfg, reqwest::Method::POST, "/api/public/setup", Some(body)).await?
            };
            // Give cloudflared a moment to connect.
            let mut v = v;
            for _ in 0..20 {
                if matches!(
                    v["tunnel"]["state"].as_str(),
                    Some("running" | "not_installed" | "error")
                ) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
                v = admin(&cfg, reqwest::Method::GET, "/api/public", None).await?;
            }
            print_public(&v);
            println!();
            println!("Everything on the public host needs a sign-in or a hub key (sk-hub-u-…).");
            println!("Stop any time: 9aihub public stop");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration_ms("30d").unwrap(), Some(30 * 86_400_000));
        assert_eq!(parse_duration_ms("12h").unwrap(), Some(12 * 3_600_000));
        assert_eq!(parse_duration_ms("2w").unwrap(), Some(14 * 86_400_000));
        assert_eq!(parse_duration_ms("90m").unwrap(), Some(90 * 60_000));
        assert_eq!(parse_duration_ms("never").unwrap(), None);
        assert!(parse_duration_ms("3y").is_err());
        assert!(parse_duration_ms("x").is_err());
    }

    #[test]
    fn owner_recovery_resets_password_lockout_and_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::env::set_var("NINEAIHUB_SECRETS", "file");
        let store = open_store(&paths).unwrap();
        let u =
            hub_server::create_user(&store, "boss", "first-password-1", UserRole::Owner).unwrap();
        for _ in 0..8 {
            store.record_login_failure(&u.id, now_ms()).unwrap();
        }
        let s = hub_store::Session {
            user_id: u.id.clone(),
            csrf: "c".into(),
            created_at_ms: now_ms(),
            expires_at_ms: now_ms() + 1000,
            last_seen_ms: now_ms(),
        };
        store.create_session("h", &s, None, None).unwrap();
        store.set_totp_enabled(&u.id, true).unwrap();
        // `9aihub user reset-password owner` finds the owner by role.
        let found = store
            .find_user("owner")
            .or_else(|_| store.owner().map(Option::unwrap))
            .unwrap();
        assert_eq!(found.id, u.id);
        hub_server::reset_password(&store, &u.id, "second-password-2").unwrap();
        store.set_totp_enabled(&u.id, false).unwrap();
        let after = store.get_user(&u.id).unwrap();
        assert_eq!(after.locked_until_ms, 0);
        assert!(!after.totp_enabled);
        assert!(store.session("h").unwrap().is_none());
        let (_, hash) = store.user_credentials("boss").unwrap().unwrap();
        assert!(hub_server::crypto::verify_password(
            "second-password-2",
            &hash
        ));
    }
}
