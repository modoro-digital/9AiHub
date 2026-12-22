//! `9aihub bridge list|enable|disable|test` (CLI Bridge, ADR-009).

use std::time::Instant;

use anyhow::{bail, Result};
use hub_bridge::{BridgeSettings, Invocation, SpawnOptions, Vendor};
use hub_ir::{ChatRequest, Message, StreamEvent};
use hub_registry::Provider;
use hub_store::Paths;
use serde_json::json;

use crate::{admin, load_config, registry, server_running};

#[derive(clap::Subcommand)]
pub enum BridgeCmd {
    /// List bridges with CLI detection and enabled state
    List,
    /// Enable a bridge (claude-cli, codex-cli, gemini-cli)
    Enable { id: String },
    /// Disable a bridge
    Disable { id: String },
    /// Send one tiny prompt through the bridge's CLI (works while disabled)
    Test {
        id: String,
        /// Model passed to the CLI (default: the CLI's own default)
        #[arg(long)]
        model: Option<String>,
    },
}

pub const TERMS_NOTE: &str = "CLI Bridge runs your own official CLI, signed in with your own \
account. You are responsible for following your vendor's terms; it is meant for personal, \
interactive-rate use. 9AIHub never reads or stores the CLI's credentials.";

fn bridges(paths: &Paths) -> Vec<Provider> {
    registry(paths)
        .providers()
        .filter(|p| p.is_bridge())
        .cloned()
        .collect()
}

fn find(paths: &Paths, id: &str) -> Result<Provider> {
    let all = bridges(paths);
    match all.iter().find(|p| p.id == id) {
        Some(p) => Ok(p.clone()),
        None => {
            let ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
            bail!("unknown bridge `{id}` (available: {})", ids.join(", "))
        }
    }
}

fn command_of(p: &Provider, s: &BridgeSettings) -> String {
    s.command
        .clone()
        .filter(|c| !c.trim().is_empty())
        .or_else(|| p.bridge.as_ref().map(|b| b.command.clone()))
        .unwrap_or_default()
}

pub async fn run(paths: &Paths, cmd: BridgeCmd) -> Result<()> {
    if crate::server_mode(&load_config(paths)?) {
        anyhow::bail!(
            "the CLI Bridge is personal and local-only; it is off in server mode \
             (consumer subscriptions must not be shared)"
        );
    }
    match cmd {
        BridgeCmd::List => list(paths).await,
        BridgeCmd::Enable { id } => set_enabled(paths, &id, true).await,
        BridgeCmd::Disable { id } => set_enabled(paths, &id, false).await,
        BridgeCmd::Test { id, model } => test(paths, &id, model).await,
    }
}

async fn list(paths: &Paths) -> Result<()> {
    let cfg = load_config(paths)?;
    let dirs = hub_bridge::search_path();
    println!(
        "{:<11} {:<8} {:<10} {:<28} LOGIN",
        "BRIDGE", "ENABLED", "CLI", "DETECTED"
    );
    for p in bridges(paths) {
        let s = cfg.bridge(&p.id);
        let def = p.bridge.as_ref();
        let d = hub_bridge::detect(&command_of(&p, &s), &dirs).await;
        let detected = match (&d.path, &d.version) {
            (Some(_), Some(v)) => v.clone(),
            (Some(_), None) => "found (version unknown)".into(),
            _ => "not found on PATH".into(),
        };
        println!(
            "{:<11} {:<8} {:<10} {:<28} {}",
            p.id,
            if s.enabled { "yes" } else { "no" },
            def.map(|b| b.command.as_str()).unwrap_or("?"),
            detected.chars().take(28).collect::<String>(),
            def.map(|b| b.login.as_str()).unwrap_or("?"),
        );
    }
    println!(
        "\nEnable one with `9aihub bridge enable <id>`, check it with `9aihub bridge test <id>`."
    );
    println!("{TERMS_NOTE}");
    Ok(())
}

async fn set_enabled(paths: &Paths, id: &str, enabled: bool) -> Result<()> {
    let p = find(paths, id)?;
    let mut cfg = load_config(paths)?;
    if server_running(&cfg).await {
        admin(
            &cfg,
            reqwest::Method::PATCH,
            &format!("/api/bridges/{id}"),
            Some(json!({ "enabled": enabled })),
        )
        .await?;
    } else {
        cfg.bridges.entry(id.to_string()).or_default().enabled = enabled;
        cfg.save(&paths.config_file)?;
    }
    if enabled {
        let login = p.bridge.as_ref().map(|b| b.login.as_str()).unwrap_or("");
        println!("Enabled {} ({}).", p.id, p.name);
        println!(
            "Use it as `{}/default`, or put it first in a profile (built-in: hub/subscription).",
            p.id
        );
        println!("If requests fail with a sign-in error, run `{login}` in a terminal.");
        println!("Requests with client tools skip the bridge by default (bridges.{id}.tools).");
        println!("\n{TERMS_NOTE}");
    } else {
        println!("Disabled {}.", p.id);
    }
    Ok(())
}

async fn test(paths: &Paths, id: &str, model: Option<String>) -> Result<()> {
    let p = find(paths, id)?;
    let cfg = load_config(paths)?;
    let model = model.unwrap_or_else(|| hub_bridge::DEFAULT_MODEL.to_string());
    if server_running(&cfg).await {
        let v = admin(
            &cfg,
            reqwest::Method::POST,
            &format!("/api/bridges/{id}/test"),
            Some(json!({ "model": model })),
        )
        .await?;
        if v["ok"].as_bool().unwrap_or(false) {
            println!(
                "ok  {}  {} ms  reply: {}",
                v["model"].as_str().unwrap_or(""),
                v["latency_ms"],
                v["reply"].as_str().unwrap_or("")
            );
            return Ok(());
        }
        bail!("{}", v["error"].as_str().unwrap_or("bridge test failed"));
    }
    // No hub running: run the CLI directly, the same way the hub would.
    let Some(def) = p.bridge.as_ref() else {
        bail!("{id} has no [bridge] definition");
    };
    let Some(vendor) = Vendor::parse(&def.vendor) else {
        bail!("unsupported bridge vendor `{}`", def.vendor);
    };
    let s = cfg.bridge(id);
    let Some(program) = hub_bridge::find_program(&command_of(&p, &s), &hub_bridge::search_path())
    else {
        bail!(
            "`{}` was not found on PATH: install {} and run `{}` in a terminal",
            def.command,
            vendor.cli_name(),
            def.login
        );
    };
    let req = ChatRequest {
        messages: vec![Message::user_text("Reply with exactly: OK")],
        ..Default::default()
    };
    let inv = Invocation::new(
        vendor,
        program,
        &model,
        hub_bridge::build_prompt(&req),
        &def.login,
    );
    let started = Instant::now();
    let mut session = hub_bridge::spawn(
        inv,
        SpawnOptions {
            timeout: s.timeout().min(std::time::Duration::from_secs(120)),
        },
        (),
    )
    .await
    .map_err(|e| anyhow::anyhow!(e.message))?;
    let mut reply = String::new();
    while let Some(item) = session.next().await {
        match item {
            Ok(StreamEvent::TextDelta { text, .. }) => reply.push_str(&text),
            Ok(StreamEvent::Stop { .. }) => {
                println!(
                    "ok  {id}/{model}  {} ms  reply: {}",
                    started.elapsed().as_millis(),
                    reply.trim()
                );
                return Ok(());
            }
            Ok(_) => {}
            Err(e) => bail!("{}", e.message),
        }
    }
    bail!("{} ended without a result", vendor.cli_name())
}
