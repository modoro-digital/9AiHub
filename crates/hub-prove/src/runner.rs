//! The attempt loop (ADR-016 §5–6): one temporary hub key per run, every task
//! × model attempted in a fresh workspace, ledger checked for the pinned model,
//! infra errors retried once, each attempt graded and stored.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hub_store::{ApiKey, KeyLimits, ProveAttempt, ProveRun, ProveTask, Store};
use sha2::{Digest, Sha256};

use crate::agent::{self, AgentConfig, AgentResult, EndReason};
use crate::grade::{self, Env, GradeTask, Verdict};
use crate::plan::{PinnedModel, Plan};
use crate::sandbox::{Limits, Sandbox};
use crate::{now_ms, scan, ProveError, Result, HARNESS};

/// Everything the loop needs besides the plan.
pub struct RunContext {
    pub store: Store,
    pub sandbox: Arc<dyn Sandbox>,
    /// `<data>/prove`
    pub prove_dir: PathBuf,
    /// `http://127.0.0.1:<port>`
    pub hub_url: String,
    pub limits: Limits,
    pub max_turns: u32,
    pub attempt_timeout: Duration,
    /// How long to wait for the hub's async ledger writes.
    pub ledger_wait: Duration,
}

impl RunContext {
    pub fn work_dir(&self) -> PathBuf {
        self.prove_dir.join("work")
    }
    pub fn oracle_cache(&self) -> PathBuf {
        self.prove_dir.join("cache").join("oracle")
    }
    pub fn agent_cache(&self) -> PathBuf {
        self.prove_dir.join("cache").join("agent")
    }
    pub fn runs_dir(&self) -> PathBuf {
        self.prove_dir.join("runs")
    }
}

fn sha256_hex(s: &str) -> String {
    let d = Sha256::digest(s.as_bytes());
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// The run's hub key; revoked when dropped (every exit path).
pub struct TempKey<'a> {
    store: &'a Store,
    pub id: String,
    pub token: String,
}

impl<'a> TempKey<'a> {
    /// `prove-<run>`: allowlist = the run's models, USD caps = the budget, 24 h expiry.
    pub fn create(
        store: &'a Store,
        run_id: &str,
        models: &[PinnedModel],
        budget: f64,
    ) -> Result<Self> {
        let token = format!(
            "{}{}",
            hub_store::HUB_KEY_PREFIX,
            hub_store::random_token(40)
        );
        let prefix = token
            .chars()
            .take(hub_store::HUB_KEY_PREFIX.len() + 4)
            .collect();
        let now = now_ms();
        let key = ApiKey {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: format!("prove-{}", &run_id[..run_id.len().min(12)]),
            user_id: None,
            prefix,
            limits: KeyLimits {
                daily_usd: Some(budget),
                monthly_usd: Some(budget),
                models: models.iter().map(|m| m.id.clone()).collect(),
                ..KeyLimits::default()
            },
            expires_at_ms: Some(now + 24 * 3_600_000),
            revoked_at_ms: None,
            created_at_ms: now,
            last_used_ms: None,
        };
        store.insert_key(&key, &sha256_hex(&token))?;
        Ok(Self {
            store,
            id: key.id,
            token,
        })
    }
}

impl Drop for TempKey<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.store.revoke_key(&self.id, now_ms()) {
            tracing::warn!(error = %e, key = %self.id, "prove: cannot revoke the run key");
        }
    }
}

/// Ledger check for one attempt: every row served by the pinned model.
#[derive(Debug, Clone, PartialEq)]
pub struct LedgerCheck {
    pub rows: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub invalid: Option<String>,
}

pub fn check_ledger(
    rows: &[hub_store::RequestLog],
    model: &PinnedModel,
    calls: u32,
) -> LedgerCheck {
    let mut c = LedgerCheck {
        rows: rows.len() as u32,
        input_tokens: 0,
        output_tokens: 0,
        cost_usd: 0.0,
        invalid: None,
    };
    for r in rows {
        c.input_tokens += r.input_tokens + r.cache_read_tokens + r.cache_write_tokens;
        c.output_tokens += r.output_tokens;
        c.cost_usd += r.cost_usd;
        if r.status < 400 {
            let served = format!(
                "{}/{}",
                r.provider.as_deref().unwrap_or("?"),
                r.model.as_deref().unwrap_or("?")
            );
            if served != model.id && c.invalid.is_none() {
                c.invalid = Some(format!("served by {served}, not {}", model.id));
            }
        }
    }
    if c.invalid.is_none() && (rows.len() as u32) < calls {
        c.invalid = Some(format!(
            "ledger has {} row(s) for {calls} call(s)",
            rows.len()
        ));
    }
    c
}

async fn ledger_rows(
    store: &Store,
    key_id: &str,
    since_ms: i64,
    calls: u32,
    wait: Duration,
) -> Vec<hub_store::RequestLog> {
    let start = Instant::now();
    loop {
        let rows = store
            .requests_for_key_since(key_id, since_ms)
            .unwrap_or_default();
        if rows.len() as u32 >= calls || start.elapsed() >= wait {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// One attempt's result before it is stored.
struct Outcome {
    outcome: &'static str,
    agent: AgentResult,
    ledger: LedgerCheck,
    duration: Duration,
    note: Option<String>,
}

#[allow(clippy::too_many_arguments)]
async fn attempt_once(
    ctx: &RunContext,
    http: &reqwest::Client,
    key: &TempKey<'_>,
    task: &ProveTask,
    model: &PinnedModel,
    attempt_usd: Option<f64>,
    patch_path: &Path,
) -> Result<Outcome> {
    let repo = PathBuf::from(&task.repo);
    let work = ctx.work_dir();
    let agent_cache = ctx.agent_cache();
    let oracle_cache = ctx.oracle_cache();
    let prompt = scan::prompt(&repo, &task.commit_sha)?;
    let env_agent = Env {
        sandbox: ctx.sandbox.as_ref(),
        work: &work,
        cache: &agent_cache,
        limits: ctx.limits,
        slot: Some("agent"),
    };
    let ws = grade::snapshot(
        env_agent,
        &repo,
        &task.parent_sha,
        None,
        task.prepare_cmd.as_deref(),
    )?;
    let ws = Arc::new(ws);
    let started_ms = now_ms();
    let start = Instant::now();
    let cfg = AgentConfig {
        hub_url: ctx.hub_url.clone(),
        key: key.token.clone(),
        model: model.clone(),
        max_turns: ctx.max_turns,
        attempt_timeout: ctx.attempt_timeout,
        attempt_usd,
        command_limits: ctx.limits,
        max_tokens: 8_192,
        test_cmd: Some(task.test_cmd.clone()),
    };
    let res = agent::run(
        &cfg,
        http,
        &prompt,
        Arc::clone(&ws),
        Arc::clone(&ctx.sandbox),
        agent_cache.clone(),
    )
    .await;
    let duration = start.elapsed();
    let (git_dir, src) = (ws.git_dir(), ws.src());
    let patch = tokio::task::spawn_blocking(move || crate::git::workspace_patch(&git_dir, &src))
        .await
        .map_err(|e| ProveError::Other(e.to_string()))??;
    drop(ws);
    if let Some(dir) = patch_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_private(patch_path, &patch)?;
    let rows = ledger_rows(
        &ctx.store,
        &key.id,
        started_ms,
        res.requests,
        ctx.ledger_wait,
    )
    .await;
    let ledger = check_ledger(&rows, model, res.requests);
    let (outcome, note): (&'static str, Option<String>) = match &res.end {
        EndReason::Infra(m) => ("infra_error", Some(m.clone())),
        _ if ledger.invalid.is_some() => ("invalid", ledger.invalid.clone()),
        EndReason::Timeout => ("timeout", None),
        EndReason::OverBudget(m) => ("over_budget", Some(m.clone())),
        _ => {
            let gt = GradeTask {
                repo: &repo,
                commit_sha: &task.commit_sha,
                parent_sha: &task.parent_sha,
                test_files: &task.test_files,
                test_cmd: &task.test_cmd,
                prepare_cmd: task.prepare_cmd.as_deref(),
            };
            let env = Env {
                sandbox: ctx.sandbox.as_ref(),
                work: &work,
                cache: &oracle_cache,
                limits: ctx.limits,
                slot: Some("grade"),
            };
            let v = grade::grade(env, gt, &patch)?;
            let note = match (&v, &res.end) {
                (Verdict::Fail(r), _) => Some(r.clone()),
                (_, EndReason::RequestError(m)) => Some(m.clone()),
                _ => None,
            };
            (v.outcome(), note)
        }
    };
    Ok(Outcome {
        outcome,
        agent: res,
        ledger,
        duration,
        note,
    })
}

fn write_private(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Execute a plan for real. The caller has already passed the paid-run gate.
pub async fn execute(
    ctx: &RunContext,
    plan: &Plan,
    tasks: &[ProveTask],
    progress: &mut (dyn FnMut(&str) + Send),
) -> Result<String> {
    let budget = plan
        .budget_usd
        .filter(|b| *b > 0.0)
        .ok_or_else(|| ProveError::Refused("a budget is required".into()))?;
    crate::sandbox::sweep_stale(&ctx.work_dir(), Duration::from_secs(6 * 3600));
    let run_id = uuid::Uuid::now_v7().simple().to_string();
    let repo = tasks.first().map(|t| t.repo.clone()).unwrap_or_default();
    let key = TempKey::create(&ctx.store, &run_id, &plan.models, budget)?;
    ctx.store.insert_prove_run(&ProveRun {
        id: run_id.clone(),
        repo,
        created_at_ms: now_ms(),
        finished_at_ms: None,
        models: plan.models.iter().map(|m| m.id.clone()).collect(),
        tasks: tasks.len() as u32,
        budget_usd: budget,
        attempt_usd: plan.attempt_usd.unwrap_or(budget),
        key_id: Some(key.id.clone()),
        harness: HARNESS.into(),
        sandbox: ctx.sandbox.name().into(),
        status: "running".into(),
    })?;
    let http = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| ProveError::Other(e.to_string()))?;
    let result = run_attempts(ctx, &http, &key, &run_id, plan, tasks, progress).await;
    let status = if result.is_ok() { "done" } else { "failed" };
    let _ = ctx.store.finish_prove_run(&run_id, status, now_ms());
    drop(key);
    result.map(|_| run_id)
}

async fn run_attempts(
    ctx: &RunContext,
    http: &reqwest::Client,
    key: &TempKey<'_>,
    run_id: &str,
    plan: &Plan,
    tasks: &[ProveTask],
    progress: &mut (dyn FnMut(&str) + Send),
) -> Result<()> {
    for (task_id, model_id) in &plan.attempts {
        let Some(task) = tasks.iter().find(|t| &t.id == task_id) else {
            continue;
        };
        let Some(model) = plan.models.iter().find(|m| &m.id == model_id) else {
            continue;
        };
        let short = &task.commit_sha[..task.commit_sha.len().min(10)];
        let attempt_id = uuid::Uuid::now_v7().simple().to_string();
        let patch_path = ctx
            .runs_dir()
            .join(run_id)
            .join(format!("{attempt_id}.patch"));
        progress(&format!("{model_id} on {short} …"));
        let mut o =
            attempt_once(ctx, http, key, task, model, plan.attempt_usd, &patch_path).await?;
        if o.outcome == "infra_error" {
            progress(&format!(
                "  infra error ({}), retrying once",
                o.note.as_deref().unwrap_or("?")
            ));
            o = attempt_once(ctx, http, key, task, model, plan.attempt_usd, &patch_path).await?;
        }
        progress(&format!(
            "  {} · {} turn(s) · ${:.4} · {:.0}s{}",
            o.outcome,
            o.agent.turns,
            o.ledger.cost_usd,
            o.duration.as_secs_f64(),
            o.note
                .as_deref()
                .map(|n| format!(" · {n}"))
                .unwrap_or_default()
        ));
        ctx.store.insert_prove_attempt(&ProveAttempt {
            id: attempt_id,
            run_id: run_id.into(),
            task_id: task.id.clone(),
            model: model.id.clone(),
            outcome: o.outcome.into(),
            input_tokens: o.ledger.input_tokens,
            output_tokens: o.ledger.output_tokens,
            cost_usd: o.ledger.cost_usd,
            duration_ms: o.duration.as_millis() as u64,
            turns: o.agent.turns,
            requests: o.agent.requests,
            invalid_reason: o.note,
            created_at_ms: now_ms(),
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> PinnedModel {
        PinnedModel {
            id: "openai/gpt-x".into(),
            provider: "openai".into(),
            model: "gpt-x".into(),
            input_per_mtok: 1.0,
            output_per_mtok: 2.0,
            cache_read_per_mtok: None,
            free_tier: false,
        }
    }

    fn row(provider: &str, model: &str, status: u16) -> hub_store::RequestLog {
        hub_store::RequestLog {
            provider: Some(provider.into()),
            model: Some(model.into()),
            status,
            input_tokens: 100,
            output_tokens: 10,
            cost_usd: 0.01,
            ..Default::default()
        }
    }

    #[test]
    fn ledger_mismatch_marks_invalid() {
        let ok = check_ledger(
            &[row("openai", "gpt-x", 200), row("openai", "gpt-x", 200)],
            &model(),
            2,
        );
        assert_eq!(ok.invalid, None);
        assert_eq!(ok.input_tokens, 200);
        assert!((ok.cost_usd - 0.02).abs() < 1e-9);
        let bad = check_ledger(
            &[row("openai", "gpt-x", 200), row("groq", "llama", 200)],
            &model(),
            2,
        );
        assert!(bad.invalid.unwrap().contains("groq/llama"));
        let missing = check_ledger(&[row("openai", "gpt-x", 200)], &model(), 2);
        assert!(missing.invalid.unwrap().contains("1 row"));
        // Failed rows (an error before any model answered) do not invalidate.
        let failed = check_ledger(&[row("groq", "llama", 503)], &model(), 1);
        assert_eq!(failed.invalid, None);
    }
}
