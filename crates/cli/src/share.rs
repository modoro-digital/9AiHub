//! `9aihub share`: read-only viewer links for the web dashboard (ADR-007).
//!
//! Creates the viewer token (`sk-hub-view-…`) if missing and prints a link
//! with the token in the URL fragment. `--tunnel` helps expose the hub through
//! `cloudflared` or `tailscale` when they are installed; 9AIHub never bundles
//! or downloads them. Only `/view/*` and the static UI are reachable through a
//! tunnel: the admin API and the proxy refuse tunnelled requests.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::ValueEnum;
use hub_store::{Config, Paths};
use serde_json::{json, Value};

use crate::{admin, load_config, local_base_url, server_running};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Tunnel {
    /// Cloudflare quick tunnel (`cloudflared tunnel --url …`): public https URL
    Cloudflare,
    /// Tailscale Serve: https on your tailnet only
    Tailscale,
}

pub struct ShareArgs {
    pub revoke: bool,
    pub rotate: bool,
    pub host: Option<String>,
    pub tunnel: Option<Tunnel>,
}

/// Sharing state as returned by `/api/share` (or derived from the config file).
struct ShareState {
    token: Option<String>,
    view_hosts: Vec<String>,
    ui_served: bool,
}

impl ShareState {
    fn from_api(v: &Value) -> Self {
        Self {
            token: v["token"].as_str().map(str::to_string),
            view_hosts: v["view_hosts"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|h| h.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            ui_served: v["ui_served"].as_bool().unwrap_or(false),
        }
    }

    fn from_config(cfg: &Config) -> Self {
        Self {
            token: cfg.viewer_token.clone(),
            view_hosts: cfg.view_hosts.clone(),
            ui_served: hub_server::ui_embedded()
                || std::env::var_os(hub_server::UI_DIR_ENV).is_some_and(|v| !v.is_empty()),
        }
    }
}

/// Create/rotate the token and record `host`, through the running server when
/// there is one (so the change is live), else in the config file.
async fn enable(paths: &Paths, rotate: bool, host: Option<&str>) -> Result<ShareState> {
    let mut cfg = load_config(paths)?;
    if server_running(&cfg).await {
        let mut body = json!({ "rotate": rotate });
        if let Some(h) = host {
            body["host"] = json!(h);
        }
        let v = admin(&cfg, reqwest::Method::POST, "/api/share", Some(body)).await?;
        return Ok(ShareState::from_api(&v));
    }
    if rotate {
        cfg.viewer_token = None;
    }
    cfg.ensure_viewer_token();
    if let Some(h) = host {
        cfg.add_view_host(h);
    }
    cfg.save(&paths.config_file)
        .with_context(|| format!("cannot write {}", paths.config_file.display()))?;
    Ok(ShareState::from_config(&cfg))
}

async fn revoke(paths: &Paths) -> Result<()> {
    let mut cfg = load_config(paths)?;
    if server_running(&cfg).await {
        admin(&cfg, reqwest::Method::DELETE, "/api/share", None).await?;
    } else {
        cfg.viewer_token = None;
        cfg.view_hosts.clear();
        cfg.save(&paths.config_file)
            .with_context(|| format!("cannot write {}", paths.config_file.display()))?;
        println!(
            "(No hub answers at {}; if one runs on another port, restart it so the change applies.)",
            local_base_url(&cfg)
        );
    }
    println!("Viewer access revoked: every shared link stops working now.");
    println!("Run `9aihub share` again to create a new link (with a new token).");
    Ok(())
}

fn https_origin(host: &str) -> String {
    format!("https://{}", hub_store::normalize_host(host))
}

fn print_links(cfg: &Config, s: &ShareState) {
    let Some(token) = &s.token else { return };
    println!(
        "Read-only dashboard links (anyone with a link can watch usage; nothing can be changed):"
    );
    println!();
    println!(
        "  This computer  {}",
        hub_server::viewer_link(&local_base_url(cfg), token)
    );
    for h in &s.view_hosts {
        println!(
            "  Remote         {}",
            hub_server::viewer_link(&https_origin(h), token)
        );
    }
    println!();
    if !s.ui_served {
        println!(
            "Note: this hub does not serve the web dashboard. Use a release build \
             (built with the `embed-ui` feature) or set {}=<apps/desktop/dist>.",
            hub_server::UI_DIR_ENV
        );
        println!();
    }
    println!("The token is in the URL fragment (#…), so it never reaches server or tunnel logs.");
    println!("Revoke with `9aihub share --revoke`; replace with `9aihub share --rotate`.");
}

pub async fn share(paths: &Paths, args: ShareArgs) -> Result<()> {
    if args.revoke {
        if args.rotate || args.host.is_some() || args.tunnel.is_some() {
            bail!("--revoke cannot be combined with --rotate, --host or --tunnel");
        }
        return revoke(paths).await;
    }
    let cfg = load_config(paths)?;
    let state = enable(paths, args.rotate, args.host.as_deref()).await?;
    match args.tunnel {
        None => {
            print_links(&cfg, &state);
            if state.view_hosts.is_empty() {
                println!();
                println!(
                    "To open it from a phone or another network, expose the hub with a tunnel:"
                );
                println!(
                    "  9aihub share --tunnel cloudflare   (public https URL, needs `cloudflared`)"
                );
                println!(
                    "  9aihub share --tunnel tailscale    (your tailnet only, needs `tailscale`)"
                );
            }
            Ok(())
        }
        Some(Tunnel::Tailscale) => tailscale(paths, &cfg).await,
        Some(Tunnel::Cloudflare) => cloudflare(paths, &cfg, &state).await,
    }
}

// --------------------------------------------------------------- PATH lookup

/// Find `name` on `PATH` (with `PATHEXT` on Windows). We never download tools.
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path).find_map(|dir| {
        exts.iter().find_map(|ext| {
            let p = dir.join(format!("{name}{ext}"));
            is_executable(&p).then_some(p)
        })
    })
}

fn is_executable(p: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(p) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    true
}

// ---------------------------------------------------------------- cloudflare

/// The `https://<name>.trycloudflare.com` URL in a `cloudflared` log line.
pub fn trycloudflare_url(line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(i) = rest.find("https://") {
        let cand: String = rest[i..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-'))
            .collect();
        let host = cand.trim_start_matches("https://").trim_end_matches('/');
        if host.ends_with(".trycloudflare.com")
            && host != "api.trycloudflare.com"
            && !host.contains('/')
        {
            return Some(format!("https://{host}"));
        }
        rest = &rest[i + "https://".len()..];
    }
    None
}

const CLOUDFLARED_HINT: &str = "cloudflared is not installed (9AIHub never downloads it). Install it, then run this again:
  macOS    brew install cloudflared
  Windows  winget install --id Cloudflare.cloudflared
  Linux    https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/";

async fn cloudflare(paths: &Paths, cfg: &Config, state: &ShareState) -> Result<()> {
    let Some(bin) = find_on_path("cloudflared") else {
        print_links(cfg, state);
        println!();
        println!("{CLOUDFLARED_HINT}");
        return Ok(());
    };
    if !server_running(cfg).await {
        bail!(
            "9AIHub is not running at {}. Start it first (`9aihub serve`), then run \
             `9aihub share --tunnel cloudflare` in another terminal",
            local_base_url(cfg)
        );
    }
    let origin = local_base_url(cfg);
    println!(
        "Starting a Cloudflare quick tunnel: {} tunnel --url {origin}",
        bin.display()
    );
    let mut child = tokio::process::Command::new(&bin)
        .args(["tunnel", "--no-autoupdate", "--url", &origin])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("cannot start {}", bin.display()))?;
    // cloudflared logs to stderr; scan both streams for the public URL.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if let Some(out) = child.stdout.take() {
        spawn_lines(out, tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        spawn_lines(err, tx);
    }
    let url = tokio::time::timeout(Duration::from_secs(45), async {
        while let Some(line) = rx.recv().await {
            if let Some(u) = trycloudflare_url(&line) {
                return Some(u);
            }
        }
        None
    })
    .await
    .ok()
    .flatten();
    let Some(url) = url else {
        let _ = child.kill().await;
        bail!("cloudflared did not print a trycloudflare.com URL within 45 s");
    };
    let state = enable(paths, false, Some(&url)).await?;
    println!();
    if let Some(token) = &state.token {
        println!("Viewer link (read-only):");
        println!();
        println!("  {}", hub_server::viewer_link(&url, token));
        println!();
    }
    println!("Anyone with this link can watch usage on this hub until you stop the tunnel");
    println!("or run `9aihub share --revoke`. Press Ctrl-C to stop the tunnel.");
    // Drain output so cloudflared never blocks on a full pipe.
    tokio::spawn(async move { while rx.recv().await.is_some() {} });
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            let _ = child.kill().await;
            println!("\nTunnel stopped.");
        }
        status = child.wait() => {
            println!("cloudflared exited ({})", status.map(|s| s.to_string()).unwrap_or_default());
        }
    }
    Ok(())
}

fn spawn_lines<R>(r: R, tx: tokio::sync::mpsc::UnboundedSender<String>)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    use tokio::io::AsyncBufReadExt;
    tokio::spawn(async move {
        let mut lines = tokio::io::BufReader::new(r).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
}

// ----------------------------------------------------------------- tailscale

/// `Self.DNSName` from `tailscale status --json`, without the trailing dot.
pub fn tailscale_dns_name(status_json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(status_json).ok()?;
    let name = v["Self"]["DNSName"].as_str()?.trim_end_matches('.');
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

const TAILSCALE_HINT: &str =
    "tailscale is not installed (9AIHub never downloads it). Install it from \
https://tailscale.com/download, sign in, then run this again.";

async fn tailscale(paths: &Paths, cfg: &Config) -> Result<()> {
    let Some(bin) = find_on_path("tailscale") else {
        print_links(cfg, &enable(paths, false, None).await?);
        println!();
        println!("{TAILSCALE_HINT}");
        return Ok(());
    };
    let dns = Command::new(&bin)
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| tailscale_dns_name(&String::from_utf8_lossy(&o.stdout)));
    let state = enable(paths, false, dns.as_deref()).await?;
    println!("Run this to serve the hub over HTTPS on your tailnet (Tailscale handles TLS):");
    println!();
    println!("  tailscale serve --bg {}", local_base_url(cfg));
    println!();
    println!("Stop it later with `tailscale serve --https=443 off` (or `tailscale serve reset`).");
    println!("Only devices on your tailnet can reach it. `tailscale funnel` would make it public:");
    println!("prefer `9aihub share --tunnel cloudflare` for a throwaway public link.");
    println!();
    match (&dns, &state.token) {
        (Some(name), Some(token)) => {
            println!("Viewer link (read-only):");
            println!();
            println!("  {}", hub_server::viewer_link(&https_origin(name), token));
        }
        _ => {
            println!("Could not read this machine's tailnet name (is Tailscale signed in?).");
            println!("Once you know it, record it: 9aihub share --host <machine>.<tailnet>.ts.net");
            print_links(cfg, &state);
        }
    }
    Ok(())
}

/// First trycloudflare URL in a recorded log (tests).
#[cfg(test)]
fn first_url_in<R: std::io::Read>(r: R) -> Option<String> {
    use std::io::BufRead;
    std::io::BufReader::new(r)
        .lines()
        .map_while(std::result::Result::ok)
        .find_map(|l| trycloudflare_url(&l))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_trycloudflare_url() {
        let log = "2026-12-21T10:00:00Z INF Requesting new quick Tunnel on trycloudflare.com...\n\
                   2026-12-21T10:00:01Z INF +--------------------------------------------------------------------------------------------+\n\
                   2026-12-21T10:00:01Z INF |  Your quick Tunnel has been created! Visit it at (it may take some time to be reachable):  |\n\
                   2026-12-21T10:00:01Z INF |  https://seasonal-quiet-lamp-river.trycloudflare.com                                       |\n";
        assert_eq!(
            first_url_in(log.as_bytes()).as_deref(),
            Some("https://seasonal-quiet-lamp-river.trycloudflare.com")
        );
        assert_eq!(
            trycloudflare_url("see https://api.trycloudflare.com/tunnel"),
            None
        );
        assert_eq!(trycloudflare_url("https://example.com"), None);
    }

    #[test]
    fn parses_tailscale_status() {
        let j = r#"{"Self": {"DNSName": "Laptop.tail1234.ts.net.", "HostName": "laptop"}}"#;
        assert_eq!(
            tailscale_dns_name(j).as_deref(),
            Some("laptop.tail1234.ts.net")
        );
        assert_eq!(tailscale_dns_name(r#"{"Self": {"DNSName": ""}}"#), None);
        assert_eq!(tailscale_dns_name("not json"), None);
    }

    #[test]
    fn path_lookup_misses_unknown_tools() {
        assert!(find_on_path("definitely-not-a-9aihub-tool").is_none());
    }
}
