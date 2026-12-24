//! `9aihub combo add|list|rm|test` (combo models, ADR-012).
//!
//! Uses the running hub's admin API when it answers, so the change is live at
//! once; otherwise edits config.toml directly (read on the next start).

use anyhow::{bail, Context, Result};
use hub_router::{validate_combos, Combo, ComboStrategy, ComboTarget, TargetClass};
use hub_store::Paths;
use serde_json::Value;

use crate::{admin, load_config, registry, server_running};

#[derive(clap::Subcommand)]
pub enum ComboCmd {
    /// Create or replace a combo: `9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol`
    Add {
        /// Name clients send as the model, e.g. `my-coder`
        name: String,
        /// Ordered `provider/model` targets; append `=N` for a round-robin weight, or
        /// `@easy` / `@hard` for the decision strategy (ADR-017)
        #[arg(required = true)]
        targets: Vec<String>,
        /// fallback (default), round-robin, cheapest-first or decision (experimental)
        #[arg(long, default_value = "fallback")]
        strategy: String,
        #[arg(long)]
        description: Option<String>,
    },
    /// List combos
    List,
    /// Delete a combo
    Rm { name: String },
    /// Send a tiny request through a combo (needs a running hub)
    Test { name: String },
}

fn parse_strategy(s: &str) -> Result<ComboStrategy> {
    Ok(match s.trim().to_ascii_lowercase().as_str() {
        "fallback" => ComboStrategy::Fallback,
        "round-robin" | "roundrobin" | "rr" => ComboStrategy::RoundRobin,
        "cheapest-first" | "cheapest" => ComboStrategy::CheapestFirst,
        "decision" => ComboStrategy::Decision,
        other => {
            bail!("unknown strategy `{other}` (fallback, round-robin, cheapest-first, decision)")
        }
    })
}

/// `provider/model`, `provider/model=3`, `provider/model@easy` or `provider/model@hard`.
fn parse_target(s: &str) -> Result<ComboTarget> {
    let s = s.trim();
    let (s, class) = match s.rsplit_once('@') {
        Some((t, c)) if c.eq_ignore_ascii_case("easy") => (t, Some(TargetClass::Easy)),
        Some((t, c)) if c.eq_ignore_ascii_case("hard") => (t, Some(TargetClass::Hard)),
        _ => (s, None),
    };
    let mut t = match s.rsplit_once('=') {
        Some((t, w)) => ComboTarget {
            target: t.trim().to_string(),
            weight: w
                .trim()
                .parse()
                .with_context(|| format!("invalid weight in `{s}`"))?,
            class: None,
        },
        None => ComboTarget::new(s.trim()),
    };
    t.class = class;
    Ok(t)
}

pub fn build(
    name: &str,
    targets: &[String],
    strategy: &str,
    description: Option<String>,
) -> Result<Combo> {
    Ok(Combo {
        name: name.to_string(),
        description: description.unwrap_or_default(),
        strategy: parse_strategy(strategy)?,
        targets: targets
            .iter()
            .map(|t| parse_target(t))
            .collect::<Result<_>>()?,
    })
}

fn print(combos: &[Combo]) {
    if combos.is_empty() {
        println!("No combos. Add one: 9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol");
        return;
    }
    for c in combos {
        let targets: Vec<String> = c
            .targets
            .iter()
            .map(|t| {
                if c.strategy == ComboStrategy::RoundRobin && t.weight != 1 {
                    format!("{}={}", t.target, t.weight)
                } else if c.strategy == ComboStrategy::Decision {
                    format!("{}@{}", t.target, t.class().as_str())
                } else {
                    t.target.clone()
                }
            })
            .collect();
        println!(
            "{:<20} {:<15} {}",
            c.name,
            c.strategy.as_str(),
            targets.join(" → ")
        );
        if !c.description.is_empty() {
            println!("{:<20} {}", "", c.description);
        }
    }
}

pub async fn run(paths: &Paths, cmd: ComboCmd) -> Result<()> {
    let cfg = load_config(paths)?;
    let live = server_running(&cfg).await;
    match cmd {
        ComboCmd::List => {
            let combos: Vec<Combo> = if live {
                serde_json::from_value(
                    admin(&cfg, reqwest::Method::GET, "/api/combos", None).await?,
                )?
            } else {
                cfg.router.combos.clone()
            };
            print(&combos);
        }
        ComboCmd::Add {
            name,
            targets,
            strategy,
            description,
        } => {
            let c = build(&name, &targets, &strategy, description)?;
            if live {
                let exists = admin(&cfg, reqwest::Method::GET, "/api/combos", None)
                    .await?
                    .as_array()
                    .is_some_and(|a| {
                        a.iter().any(|v| {
                            v["name"].as_str() == Some(name.trim().to_ascii_lowercase().as_str())
                        })
                    });
                let body = serde_json::to_value(&c)?;
                let path = format!("/api/combos/{}", c.name.trim().to_ascii_lowercase());
                if exists {
                    admin(&cfg, reqwest::Method::PUT, &path, Some(body)).await?;
                } else {
                    admin(&cfg, reqwest::Method::POST, "/api/combos", Some(body)).await?;
                }
            } else {
                let mut cfg = cfg;
                let mut combos = cfg.router.combos.clone();
                let key = c.name.trim().to_ascii_lowercase();
                combos.retain(|x| x.name != key);
                combos.push(c);
                validate_combos(&mut combos, &registry(paths), &cfg.router.profiles)
                    .map_err(anyhow::Error::msg)?;
                cfg.router.combos = combos;
                cfg.save(&paths.config_file)?;
            }
            println!(
                "Saved. Clients can now use model `{}`.",
                name.trim().to_ascii_lowercase()
            );
        }
        ComboCmd::Rm { name } => {
            let key = name.trim().to_ascii_lowercase();
            if live {
                admin(
                    &cfg,
                    reqwest::Method::DELETE,
                    &format!("/api/combos/{key}"),
                    None,
                )
                .await?;
            } else {
                let mut cfg = cfg;
                let before = cfg.router.combos.len();
                cfg.router.combos.retain(|c| c.name != key);
                if cfg.router.combos.len() == before {
                    bail!("no combo named `{key}`");
                }
                cfg.save(&paths.config_file)?;
            }
            println!("Removed combo `{key}`.");
        }
        ComboCmd::Test { name } => {
            if !live {
                bail!("the hub is not running; start it with `9aihub serve`");
            }
            let key = name.trim().to_ascii_lowercase();
            let v: Value = admin(
                &cfg,
                reqwest::Method::POST,
                &format!("/api/combos/{key}/test"),
                None,
            )
            .await?;
            if v["ok"].as_bool() == Some(true) {
                println!(
                    "OK in {} ms: answered by {} (attempt {})",
                    v["latency_ms"],
                    v["answered_by"].as_str().unwrap_or("?"),
                    v["attempts"]
                );
            } else {
                bail!(
                    "test failed (HTTP {}): {}",
                    v["status"],
                    v["error"].as_str().unwrap_or("unknown error")
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_combo_with_weights() {
        let c = build(
            "x",
            &["a/b=3".into(), "c/d".into()],
            "round-robin",
            Some("d".into()),
        )
        .unwrap();
        assert_eq!(c.strategy, ComboStrategy::RoundRobin);
        assert_eq!(c.targets[0].weight, 3);
        assert_eq!(c.targets[1].weight, 1);
        assert!(build("x", &["a/b=x".into()], "fallback", None).is_err());
        assert!(build("x", &["a/b".into()], "random", None).is_err());
    }

    #[test]
    fn builds_decision_combo() {
        let c = build(
            "auto",
            &[
                "a/strong@hard".into(),
                "b/cheap:free@easy".into(),
                "c/d".into(),
            ],
            "decision",
            None,
        )
        .unwrap();
        assert_eq!(c.strategy, ComboStrategy::Decision);
        assert_eq!(c.targets[0].class, Some(TargetClass::Hard));
        assert_eq!(c.targets[1].target, "b/cheap:free");
        assert_eq!(c.targets[1].class, Some(TargetClass::Easy));
        assert_eq!(c.targets[2].class(), TargetClass::Hard);
    }
}
