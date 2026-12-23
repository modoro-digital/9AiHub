//! `9aihub guard list|resume <id>` (Runaway Guard, ADR-015). Guard state lives
//! in the running hub's memory, so these use its admin API. In server mode
//! the admin token is refused over HTTP: use the dashboard's Guard panel.

use anyhow::{bail, Result};
use hub_store::Paths;
use serde_json::Value;

use crate::{admin, load_config, server_mode, server_running};

#[derive(clap::Subcommand)]
pub enum GuardCmd {
    /// Warned and blocked agent sessions, and what the guard saved
    List,
    /// Unblock a session (id from `9aihub guard list`)
    Resume { id: String },
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn ago(ms: i64) -> String {
    let s = ((now_ms() - ms).max(0) / 1000) as u64;
    match s {
        0..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        _ => format!("{}h ago", s / 3600),
    }
}

fn print(v: &Value) {
    let t = &v["totals"];
    println!(
        "Runaway Guard: mode {} · {} warning(s), {} block(s), {} blocked request(s) · saved ~{} tokens / ${:.2}",
        v["config"]["mode"].as_str().unwrap_or("?"),
        t["warnings"].as_u64().unwrap_or(0),
        t["blocks"].as_u64().unwrap_or(0),
        t["blocked_requests"].as_u64().unwrap_or(0),
        t["saved_tokens"].as_u64().unwrap_or(0),
        t["saved_usd"].as_f64().unwrap_or(0.0),
    );
    let sessions = v["sessions"].as_array().cloned().unwrap_or_default();
    if sessions.is_empty() {
        println!("No warned or blocked sessions.");
    } else {
        println!(
            "{:<13} {:<8} {:<14} {:<12} {:<9} reason",
            "id", "state", "key", "client", "seen"
        );
        for s in sessions {
            println!(
                "{:<13} {:<8} {:<14} {:<12} {:<9} {}",
                s["id"].as_str().unwrap_or("?"),
                s["state"].as_str().unwrap_or("?"),
                s["key_name"].as_str().unwrap_or("owner"),
                s["client"].as_str().unwrap_or("-"),
                ago(s["last_seen_ms"].as_i64().unwrap_or(0)),
                s["reason"].as_str().unwrap_or(""),
            );
        }
    }
    let sh = &v["shield"]["stats"];
    println!(
        "Secret Shield: mode {} · {} secret(s) masked in {} request(s), {} restored",
        v["shield"]["config"]["mode"].as_str().unwrap_or("?"),
        sh["secrets_masked"].as_u64().unwrap_or(0),
        sh["requests_masked"].as_u64().unwrap_or(0),
        sh["restored"].as_u64().unwrap_or(0),
    );
    if let Some(m) = sh["by_type"].as_object().filter(|m| !m.is_empty()) {
        let parts: Vec<String> = m.iter().map(|(k, n)| format!("{k} {n}")).collect();
        println!("  by type: {}", parts.join(", "));
    }
}

pub async fn run(paths: &Paths, cmd: GuardCmd) -> Result<()> {
    let cfg = load_config(paths)?;
    if server_mode(&cfg) {
        bail!(
            "this hub runs in server mode: guard state lives in the server's memory and the \
             admin token is not accepted over HTTP. Use the Guard panel on the dashboard \
             (signed in as the owner)"
        );
    }
    if !server_running(&cfg).await {
        bail!("9AIHub is not running; guard state exists only while it runs (`9aihub serve`)");
    }
    match cmd {
        GuardCmd::List => {
            let v = admin(&cfg, reqwest::Method::GET, "/api/guard", None).await?;
            print(&v);
        }
        GuardCmd::Resume { id } => {
            let path = format!("/api/guard/{}/resume", id.trim());
            let v = admin(&cfg, reqwest::Method::POST, &path, None).await?;
            println!("Resumed {} session(s).", v["resumed"].as_u64().unwrap_or(0));
        }
    }
    Ok(())
}
