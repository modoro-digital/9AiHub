//! Prove (ADR-016): `[prove]` settings and the task / run / attempt tables
//! (schema v6). Only metadata is stored here: commit SHAs, paths, counts and
//! outcomes. Prompts are re-read from git; patches live in files.

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::store::{row_to_log, to_u64};
use crate::{RequestLog, Result, Store, StoreError};

/// `[prove]` in config.toml.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProveConfig {
    /// Real (paid) runs are refused unless this is true. Default false.
    pub allow_paid: bool,
    /// Test command used instead of detection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test_cmd: Option<String>,
    /// Dependency fetch command used instead of detection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepare_cmd: Option<String>,
    /// `auto` | `docker` | `bwrap` | `local`.
    pub sandbox: String,
    /// Container image for the docker sandbox (default: chosen by language).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Wall-clock limit per command, seconds.
    pub timeout_secs: u64,
    /// stdout + stderr kept per command, bytes.
    pub output_limit: usize,
}

impl Default for ProveConfig {
    fn default() -> Self {
        Self {
            allow_paid: false,
            test_cmd: None,
            prepare_cmd: None,
            sandbox: "auto".into(),
            image: None,
            timeout_secs: 600,
            output_limit: 256 * 1024,
        }
    }
}

impl ProveConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A verified commit that can be replayed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProveTask {
    pub id: String,
    /// Canonical repository path.
    pub repo: String,
    pub commit_sha: String,
    pub parent_sha: String,
    /// Changed files / lines (non-ignored paths).
    pub files: u32,
    pub lines: u32,
    /// Bytes of the files the commit touched (at the commit), for the cost estimate.
    pub touched_bytes: u64,
    /// Test files of the commit (relative paths), applied before grading.
    pub test_files: Vec<String>,
    pub test_cmd: String,
    pub prepare_cmd: Option<String>,
    pub verified_at_ms: i64,
    pub dropped: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProveRun {
    pub id: String,
    pub repo: String,
    pub created_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    pub models: Vec<String>,
    pub tasks: u32,
    pub budget_usd: f64,
    pub attempt_usd: f64,
    pub key_id: Option<String>,
    pub harness: String,
    pub sandbox: String,
    /// `running` | `done` | `failed` | `stopped`.
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProveAttempt {
    pub id: String,
    pub run_id: String,
    pub task_id: String,
    /// `provider/model`.
    pub model: String,
    /// `pass` | `fail` | `timeout` | `over_budget` | `infra_error` | `invalid`.
    pub outcome: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub duration_ms: u64,
    pub turns: u32,
    pub requests: u32,
    pub invalid_reason: Option<String>,
    pub created_at_ms: i64,
}

fn json_vec(s: String) -> Vec<String> {
    serde_json::from_str(&s).unwrap_or_default()
}

fn row_to_task(r: &Row<'_>) -> rusqlite::Result<ProveTask> {
    Ok(ProveTask {
        id: r.get("id")?,
        repo: r.get("repo")?,
        commit_sha: r.get("commit_sha")?,
        parent_sha: r.get("parent_sha")?,
        files: r.get::<_, i64>("files")?.max(0) as u32,
        lines: r.get::<_, i64>("lines")?.max(0) as u32,
        touched_bytes: to_u64(r.get("touched_bytes")?),
        test_files: json_vec(r.get("test_files")?),
        test_cmd: r.get("test_cmd")?,
        prepare_cmd: r.get("prepare_cmd")?,
        verified_at_ms: r.get("verified_at_ms")?,
        dropped: r.get::<_, i64>("dropped")? != 0,
    })
}

fn row_to_run(r: &Row<'_>) -> rusqlite::Result<ProveRun> {
    Ok(ProveRun {
        id: r.get("id")?,
        repo: r.get("repo")?,
        created_at_ms: r.get("created_at_ms")?,
        finished_at_ms: r.get("finished_at_ms")?,
        models: json_vec(r.get("models")?),
        tasks: r.get::<_, i64>("tasks")?.max(0) as u32,
        budget_usd: r.get("budget_usd")?,
        attempt_usd: r.get("attempt_usd")?,
        key_id: r.get("key_id")?,
        harness: r.get("harness")?,
        sandbox: r.get("sandbox")?,
        status: r.get("status")?,
    })
}

fn row_to_attempt(r: &Row<'_>) -> rusqlite::Result<ProveAttempt> {
    Ok(ProveAttempt {
        id: r.get("id")?,
        run_id: r.get("run_id")?,
        task_id: r.get("task_id")?,
        model: r.get("model")?,
        outcome: r.get("outcome")?,
        input_tokens: to_u64(r.get("input_tokens")?),
        output_tokens: to_u64(r.get("output_tokens")?),
        cost_usd: r.get("cost_usd")?,
        duration_ms: to_u64(r.get("duration_ms")?),
        turns: r.get::<_, i64>("turns")?.max(0) as u32,
        requests: r.get::<_, i64>("requests")?.max(0) as u32,
        invalid_reason: r.get("invalid_reason")?,
        created_at_ms: r.get("created_at_ms")?,
    })
}

fn i(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl Store {
    /// Insert or refresh a task (unique on repo + commit). Keeps `dropped` and `id`
    /// of an existing row. Returns the stored task.
    pub fn upsert_prove_task(&self, t: &ProveTask) -> Result<ProveTask> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO prove_tasks (id, repo, commit_sha, parent_sha, files, lines, touched_bytes,
                                      test_files, test_cmd, prepare_cmd, verified_at_ms, dropped)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT (repo, commit_sha) DO UPDATE SET
                parent_sha = excluded.parent_sha, files = excluded.files, lines = excluded.lines,
                touched_bytes = excluded.touched_bytes, test_files = excluded.test_files,
                test_cmd = excluded.test_cmd, prepare_cmd = excluded.prepare_cmd,
                verified_at_ms = excluded.verified_at_ms",
            params![
                t.id,
                t.repo,
                t.commit_sha,
                t.parent_sha,
                i64::from(t.files),
                i64::from(t.lines),
                i(t.touched_bytes),
                serde_json::to_string(&t.test_files).unwrap_or_else(|_| "[]".into()),
                t.test_cmd,
                t.prepare_cmd,
                t.verified_at_ms,
                i64::from(t.dropped),
            ],
        )?;
        conn.query_row(
            "SELECT * FROM prove_tasks WHERE repo = ?1 AND commit_sha = ?2",
            params![t.repo, t.commit_sha],
            row_to_task,
        )
        .map_err(Into::into)
    }

    /// Tasks of a repo, newest verification first (dropped ones included).
    pub fn list_prove_tasks(&self, repo: &str) -> Result<Vec<ProveTask>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM prove_tasks WHERE repo = ?1 ORDER BY verified_at_ms DESC, id",
        )?;
        let rows = stmt.query_map([repo], row_to_task)?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    pub fn get_prove_task(&self, id: &str) -> Result<ProveTask> {
        let conn = self.conn.lock();
        conn.query_row("SELECT * FROM prove_tasks WHERE id = ?1", [id], row_to_task)
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("prove task {id}")))
    }

    /// Mark a task dropped (or restore it).
    pub fn set_prove_task_dropped(&self, id: &str, dropped: bool) -> Result<()> {
        let conn = self.conn.lock();
        let n = conn.execute(
            "UPDATE prove_tasks SET dropped = ?2 WHERE id = ?1 OR commit_sha LIKE ?1 || '%'",
            params![id, i64::from(dropped)],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("prove task {id}")));
        }
        Ok(())
    }

    pub fn insert_prove_run(&self, r: &ProveRun) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO prove_runs (id, repo, created_at_ms, finished_at_ms, models, tasks,
                                     budget_usd, attempt_usd, key_id, harness, sandbox, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                r.id,
                r.repo,
                r.created_at_ms,
                r.finished_at_ms,
                serde_json::to_string(&r.models).unwrap_or_else(|_| "[]".into()),
                i64::from(r.tasks),
                r.budget_usd,
                r.attempt_usd,
                r.key_id,
                r.harness,
                r.sandbox,
                r.status,
            ],
        )?;
        Ok(())
    }

    pub fn finish_prove_run(&self, id: &str, status: &str, finished_at_ms: i64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE prove_runs SET status = ?2, finished_at_ms = ?3 WHERE id = ?1",
            params![id, status, finished_at_ms],
        )?;
        Ok(())
    }

    /// Runs, newest first.
    pub fn list_prove_runs(&self, limit: usize) -> Result<Vec<ProveRun>> {
        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare_cached("SELECT * FROM prove_runs ORDER BY created_at_ms DESC LIMIT ?1")?;
        let rows = stmt.query_map([i(limit as u64)], row_to_run)?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    pub fn get_prove_run(&self, id: &str) -> Result<ProveRun> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT * FROM prove_runs WHERE id = ?1 OR id LIKE ?1 || '%' ORDER BY created_at_ms DESC LIMIT 1",
            [id],
            row_to_run,
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("prove run {id}")))
    }

    pub fn insert_prove_attempt(&self, a: &ProveAttempt) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO prove_attempts (id, run_id, task_id, model, outcome, input_tokens,
                                         output_tokens, cost_usd, duration_ms, turns, requests,
                                         invalid_reason, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                a.id,
                a.run_id,
                a.task_id,
                a.model,
                a.outcome,
                i(a.input_tokens),
                i(a.output_tokens),
                a.cost_usd,
                i(a.duration_ms),
                i64::from(a.turns),
                i64::from(a.requests),
                a.invalid_reason,
                a.created_at_ms,
            ],
        )?;
        Ok(())
    }

    pub fn list_prove_attempts(&self, run_id: &str) -> Result<Vec<ProveAttempt>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM prove_attempts WHERE run_id = ?1 ORDER BY created_at_ms, id",
        )?;
        let rows = stmt.query_map([run_id], row_to_attempt)?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    /// Ledger rows made with one hub key at or after `since_ms`, oldest first.
    pub fn requests_for_key_since(&self, key_id: &str, since_ms: i64) -> Result<Vec<RequestLog>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM requests WHERE key_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms, id",
        )?;
        let rows = stmt.query_map(params![key_id, since_ms], row_to_log)?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }
}
