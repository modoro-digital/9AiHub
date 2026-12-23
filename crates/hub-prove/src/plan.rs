//! Attempt plan, cost estimate and the paid-run gate (ADR-016 §7).

use hub_ir::Usage;
use hub_registry::Registry;
use hub_store::ProveTask;
use serde::Serialize;

/// Turns assumed per attempt for the estimate.
pub const EST_TURNS: u64 = 12;
/// Fixed context per turn (system prompt, tool schemas, listings).
pub const EST_BASE_CTX: u64 = 4_000;

/// A model resolved against the catalog.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PinnedModel {
    /// `provider/model` exactly as sent to the hub (canonical ids).
    pub id: String,
    pub provider: String,
    pub model: String,
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
    pub cache_read_per_mtok: Option<f64>,
    /// Listed in the provider's free tier (data-use terms may differ).
    pub free_tier: bool,
}

/// Resolve `provider/model` names. Profiles (`hub/…`), combos and bare names are
/// refused: an attempt must be pinned to one model.
pub fn resolve_models(registry: &Registry, names: &[String]) -> Result<Vec<PinnedModel>, String> {
    let mut out: Vec<PinnedModel> = Vec::new();
    for raw in names {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        if name.to_ascii_lowercase().starts_with("hub/") {
            return Err(format!(
                "'{name}' is a profile; Prove needs pinned provider/model names"
            ));
        }
        let Some((prov, model)) = name.split_once('/') else {
            return Err(format!("'{name}' is not provider/model"));
        };
        let Some(p) = registry.get(prov) else {
            return Err(format!("unknown provider '{prov}' in '{name}'"));
        };
        if p.is_bridge() {
            return Err(format!(
                "'{name}' is a CLI Bridge model; the bridge has no client tools (spec non-goal)"
            ));
        }
        let Some(m) = p.model(model) else {
            return Err(format!(
                "'{name}' is not in the catalog (see `9aihub providers`)"
            ));
        };
        let id = format!("{}/{}", p.id, m.id);
        if out.iter().any(|x| x.id == id) {
            continue;
        }
        out.push(PinnedModel {
            free_tier: p.is_free_tier_model(&m.id),
            id,
            provider: p.id.clone(),
            model: m.id.clone(),
            input_per_mtok: m.input_per_mtok,
            output_per_mtok: m.output_per_mtok,
            cache_read_per_mtok: m.cache_read_per_mtok,
        });
    }
    if out.is_empty() {
        return Err("no models given (--models provider/model,…)".into());
    }
    Ok(out)
}

/// Token estimate for one attempt on a task.
pub fn estimate_tokens(task: &ProveTask) -> Usage {
    let touched = task.touched_bytes / 4;
    let diff = u64::from(task.lines) * 12;
    Usage {
        input_tokens: EST_TURNS * (EST_BASE_CTX + 3 * touched),
        output_tokens: 1_500 * EST_TURNS / 4 + 2 * diff,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    }
}

pub fn price(m: &PinnedModel, u: &Usage) -> f64 {
    (u.input_tokens as f64 * m.input_per_mtok + u.output_tokens as f64 * m.output_per_mtok) / 1e6
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelEstimate {
    pub model: String,
    pub attempts: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub usd: f64,
    pub free_tier: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub tasks: Vec<String>,
    pub models: Vec<PinnedModel>,
    /// `(task id, model id)` in run order (task-major so every model sees each task).
    pub attempts: Vec<(String, String)>,
    pub per_model: Vec<ModelEstimate>,
    pub estimate_usd: f64,
    /// Hard cap for the whole run (the hub key's USD limit).
    pub budget_usd: Option<f64>,
    /// Per-attempt cap.
    pub attempt_usd: Option<f64>,
    /// Providers that receive repository code.
    pub providers: Vec<String>,
}

pub fn build(
    tasks: &[ProveTask],
    models: Vec<PinnedModel>,
    budget_usd: Option<f64>,
    attempt_usd: Option<f64>,
) -> Plan {
    let mut attempts = Vec::new();
    for t in tasks {
        for m in &models {
            attempts.push((t.id.clone(), m.id.clone()));
        }
    }
    let per_model: Vec<ModelEstimate> = models
        .iter()
        .map(|m| {
            let (mut i, mut o, mut usd) = (0, 0, 0.0);
            for t in tasks {
                let u = estimate_tokens(t);
                i += u.input_tokens;
                o += u.output_tokens;
                usd += price(m, &u);
            }
            ModelEstimate {
                model: m.id.clone(),
                attempts: tasks.len(),
                input_tokens: i,
                output_tokens: o,
                usd,
                free_tier: m.free_tier,
            }
        })
        .collect();
    let estimate_usd = per_model.iter().map(|m| m.usd).sum();
    let n = attempts.len().max(1) as f64;
    let attempt_usd = match (attempt_usd, budget_usd) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(2.0 * b / n),
        (None, None) => None,
    }
    .map(|a| match budget_usd {
        Some(b) => a.min(b),
        None => a,
    });
    let mut providers: Vec<String> = models.iter().map(|m| m.provider.clone()).collect();
    providers.dedup();
    Plan {
        tasks: tasks.iter().map(|t| t.id.clone()).collect(),
        models,
        attempts,
        per_model,
        estimate_usd,
        budget_usd,
        attempt_usd,
        providers,
    }
}

/// Inputs of the paid-run gate.
#[derive(Debug, Clone, Copy)]
pub struct GateInput {
    pub allow_paid: bool,
    pub budget_usd: Option<f64>,
    pub yes: bool,
    pub sandbox_isolates: bool,
    pub unsafe_local: bool,
    pub tasks_available: usize,
    pub hub_up: bool,
}

/// Every reason a real run must not start (empty = go).
pub fn gate(g: GateInput) -> Vec<String> {
    let mut p = Vec::new();
    if !g.allow_paid {
        p.push("`[prove] allow_paid = true` is not set in config.toml (off by default)".into());
    }
    match g.budget_usd {
        Some(b) if b > 0.0 && b.is_finite() => {}
        _ => p.push("no budget: pass --budget-usd <USD> (the run's hard cap)".into()),
    }
    if !g.yes {
        p.push("not confirmed: pass --yes after reading the plan".into());
    }
    if !g.sandbox_isolates && !g.unsafe_local {
        p.push(
            "no container or bubblewrap sandbox found: install Docker (or bwrap on Linux), \
             or pass --unsafe-local to run model-written commands as plain processes"
                .into(),
        );
    }
    if g.tasks_available < crate::MIN_TASKS {
        p.push(format!(
            "only {} usable task(s); Prove needs at least {} (run `9aihub prove scan`)",
            g.tasks_available,
            crate::MIN_TASKS
        ));
    }
    if !g.hub_up {
        p.push("the hub is not running (start `9aihub serve`)".into());
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(lines: u32, bytes: u64) -> ProveTask {
        ProveTask {
            id: format!("t{lines}"),
            repo: "/r".into(),
            commit_sha: "c".into(),
            parent_sha: "p".into(),
            files: 2,
            lines,
            touched_bytes: bytes,
            test_files: vec![],
            test_cmd: "true".into(),
            prepare_cmd: None,
            verified_at_ms: 0,
            dropped: false,
        }
    }

    #[test]
    fn refuses_profiles_and_unknown_models() {
        let r = Registry::builtin();
        assert!(resolve_models(&r, &["hub/coding".into()])
            .unwrap_err()
            .contains("profile"));
        assert!(resolve_models(&r, &["gpt".into()]).is_err());
        assert!(resolve_models(&r, &["nope/x".into()])
            .unwrap_err()
            .contains("unknown provider"));
        assert!(resolve_models(&r, &["openai/not-a-model".into()])
            .unwrap_err()
            .contains("catalog"));
        let m = resolve_models(&r, &["openai/gpt-6.3-astra".into()]).unwrap();
        assert_eq!(m[0].id, "openai/gpt-6.3-astra");
        assert!(m[0].input_per_mtok > 0.0);
    }

    #[test]
    fn dry_run_estimate_uses_catalog_prices() {
        let r = Registry::builtin();
        let models = resolve_models(&r, &["openai/gpt-6.3-astra".into()]).unwrap();
        let tasks = vec![task(100, 8_000), task(40, 2_000)];
        let plan = build(&tasks, models.clone(), Some(10.0), None);
        assert_eq!(plan.attempts.len(), 2);
        // Task 1: input 12 × (4000 + 3×2000) = 120 000; output 4 500 + 2 400 = 6 900.
        let u = estimate_tokens(&tasks[0]);
        assert_eq!(u.input_tokens, 120_000);
        assert_eq!(u.output_tokens, 6_900);
        let m = &models[0];
        let expect = (120_000.0 * m.input_per_mtok + 6_900.0 * m.output_per_mtok) / 1e6
            + price(m, &estimate_tokens(&tasks[1]));
        assert!((plan.estimate_usd - expect).abs() < 1e-9);
        assert_eq!(plan.attempt_usd, Some(10.0));
        assert_eq!(plan.providers, vec!["openai".to_string()]);
    }

    #[test]
    fn paid_run_refused_without_flag_budget_yes() {
        let ok = GateInput {
            allow_paid: true,
            budget_usd: Some(5.0),
            yes: true,
            sandbox_isolates: true,
            unsafe_local: false,
            tasks_available: 5,
            hub_up: true,
        };
        assert!(gate(ok).is_empty());
        let p = gate(GateInput {
            allow_paid: false,
            budget_usd: None,
            yes: false,
            ..ok
        });
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(p[0].contains("allow_paid"));
        assert!(gate(GateInput {
            budget_usd: Some(0.0),
            ..ok
        })[0]
            .contains("budget"));
        assert!(gate(GateInput {
            sandbox_isolates: false,
            ..ok
        })[0]
            .contains("--unsafe-local"));
        assert!(gate(GateInput {
            sandbox_isolates: false,
            unsafe_local: true,
            ..ok
        })
        .is_empty());
        assert!(gate(GateInput {
            tasks_available: 4,
            ..ok
        })[0]
            .contains("at least 5"));
    }
}
