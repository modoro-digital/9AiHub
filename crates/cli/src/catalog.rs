//! `9aihub catalog status|update`: the free, signed model & price catalog (ADR-013).
//!
//! Uses the running hub's admin API when it answers (the update is live at once);
//! otherwise reads / updates the cache in the data directory (used on the next start).

use anyhow::{bail, Result};
use hub_server::catalog::{offline_status, offline_update, CatalogStatus};
use hub_store::Paths;

use crate::{admin, load_config, server_running};

#[derive(clap::Subcommand)]
pub enum CatalogCmd {
    /// Show the catalog version in use, when it was fetched and the last error
    Status,
    /// Check for a newer signed catalog now
    Update,
}

fn when(ms: Option<i64>) -> String {
    ms.and_then(|t| jiff::Timestamp::from_millisecond(t).ok())
        .map(|t| t.strftime("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|| "never".into())
}

fn print(s: &CatalogStatus) {
    let source = if s.source == "remote" {
        format!(
            "signed catalog {} (generated {})",
            s.version,
            s.generated_at.as_deref().unwrap_or("?")
        )
    } else {
        format!("built-in data of this build ({})", s.builtin_version)
    };
    println!("{:<14} {source}", "Catalog");
    if !s.key_configured {
        println!(
            "{:<14} not enabled in this build yet (no signing key); docs/catalog.md",
            "Updates"
        );
        return;
    }
    println!(
        "{:<14} {}",
        "Auto-update",
        if s.auto_update { "on (daily)" } else { "off" }
    );
    println!("{:<14} {}", "Source", s.url);
    if s.source == "remote" {
        println!(
            "{:<14} {} updated, {} added",
            "Providers", s.providers_updated, s.providers_added
        );
        println!("{:<14} {}", "Fetched", when(s.fetched_at_ms));
    }
    println!("{:<14} {}", "Last check", when(s.last_checked_ms));
    if s.auto_update {
        println!("{:<14} {}", "Next check", when(s.next_check_ms));
    }
    if let Some(ok) = s.signature_ok {
        println!(
            "{:<14} {}",
            "Signature",
            if ok { "valid" } else { "INVALID (rejected)" }
        );
    }
    if let Some(e) = &s.last_error {
        println!("{:<14} {e}", "Last error");
    }
    for k in &s.skipped {
        println!("{:<14} {k}", "Skipped");
    }
}

pub async fn run(paths: &Paths, cmd: CatalogCmd) -> Result<()> {
    let cfg = load_config(paths)?;
    let live = server_running(&cfg).await;
    let status: CatalogStatus = match cmd {
        CatalogCmd::Status if live => {
            serde_json::from_value(admin(&cfg, reqwest::Method::GET, "/api/catalog", None).await?)?
        }
        CatalogCmd::Status => offline_status(paths, &cfg.catalog),
        CatalogCmd::Update if live => serde_json::from_value(
            admin(&cfg, reqwest::Method::POST, "/api/catalog/refresh", None).await?,
        )?,
        CatalogCmd::Update => {
            let s = offline_status(paths, &cfg.catalog);
            if !s.key_configured {
                print(&s);
                bail!("catalog updates are not enabled in this build");
            }
            match offline_update(paths, &cfg.catalog).await {
                Ok(s) => s,
                Err(e) => bail!("{e}"),
            }
        }
    };
    print(&status);
    Ok(())
}
