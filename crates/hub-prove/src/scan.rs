//! `9aihub prove scan` (ADR-016 §2): walk history, apply the selection rules,
//! verify each candidate with the oracle check. Spends nothing, sends nothing.

use std::path::{Path, PathBuf};

use hub_store::{ProveTask, Store};
use serde::Serialize;

use crate::detect::{self, GitTree};
use crate::grade::{self, Env, Overlay};
use crate::select::{self, SizeLimits};
use crate::{git, now_ms, Result};

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub repo: PathBuf,
    /// Commits examined (newest first, merges excluded).
    pub limit: usize,
    /// `git log --since` value.
    pub since: Option<String>,
    /// Stop after this many verified tasks.
    pub max_tasks: usize,
    pub test_cmd: Option<String>,
    pub prepare_cmd: Option<String>,
    pub size: SizeLimits,
    /// Runs per side for the flake check (spec: 2).
    pub runs: u32,
}

impl ScanOptions {
    pub fn new(repo: PathBuf) -> Self {
        Self {
            repo,
            limit: 200,
            since: None,
            max_tasks: 10,
            test_cmd: None,
            prepare_cmd: None,
            size: SizeLimits::default(),
            runs: 2,
        }
    }
}

/// One examined commit.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ScanEntry {
    pub sha: String,
    pub subject: String,
    /// `task` | `skipped` | `failed_oracle`.
    pub status: String,
    pub reason: Option<String>,
    pub files: u32,
    pub lines: u32,
    pub test_cmd: Option<String>,
    /// Saved task id (`status = task`).
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanReport {
    pub repo: String,
    pub sandbox: String,
    pub examined: usize,
    /// Commits that passed the static rules (before the oracle check).
    pub candidates: usize,
    pub tasks: Vec<TaskView>,
    pub entries: Vec<ScanEntry>,
    /// Fewer than [`crate::MIN_TASKS`] usable tasks.
    pub too_few: bool,
}

/// A task with its prompt, for display.
#[derive(Debug, Clone, Serialize)]
pub struct TaskView {
    #[serde(flatten)]
    pub task: ProveTask,
    pub prompt: String,
}

/// Prompt for a task: the full commit message (never the diff or test names).
pub fn prompt(repo: &Path, sha: &str) -> Result<String> {
    git::message(repo, sha)
}

fn entry(c: &git::CommitInfo, status: &str, reason: Option<String>) -> ScanEntry {
    ScanEntry {
        sha: c.sha.clone(),
        subject: c.subject.clone(),
        status: status.into(),
        reason,
        files: 0,
        lines: 0,
        test_cmd: None,
        task_id: None,
    }
}

/// Scan `opts.repo`. Verified tasks are saved to `store` when given.
pub fn scan(
    opts: &ScanOptions,
    env: Env<'_>,
    store: Option<&Store>,
    progress: &mut dyn FnMut(&str),
) -> Result<ScanReport> {
    let repo = git::toplevel(&opts.repo)?;
    let repo_key = repo.to_string_lossy().into_owned();
    let commits = git::log(&repo, opts.limit, opts.since.as_deref())?;
    let mut entries = Vec::new();
    let mut tasks = Vec::new();
    let mut candidates = 0;
    for c in &commits {
        if tasks.len() >= opts.max_tasks {
            break;
        }
        if c.parents.len() != 1 {
            entries.push(entry(c, "skipped", Some("root commit".into())));
            continue;
        }
        let msg = git::message(&repo, &c.sha)?;
        if let Err(r) = select::message_ok(&msg) {
            entries.push(entry(c, "skipped", Some(r.into())));
            continue;
        }
        let changes = git::changes(&repo, &c.sha)?;
        let cand = match select::evaluate(&changes, opts.size) {
            Ok(x) => x,
            Err(r) => {
                entries.push(entry(c, "skipped", Some(r)));
                continue;
            }
        };
        if select::has_secret(&git::diff(&repo, &c.sha)?) {
            entries.push(entry(
                c,
                "skipped",
                Some("diff contains a secret-looking string".into()),
            ));
            continue;
        }
        let tree = GitTree::new(&repo, &c.sha)?;
        let detected = detect::detect(&tree, &cand.test_files);
        let test_cmd = match (&opts.test_cmd, &detected) {
            (Some(t), _) => t.clone(),
            (None, Some(d)) => d.test.clone(),
            (None, None) => {
                entries.push(entry(
                    c,
                    "skipped",
                    Some("no test command detected (use --test-cmd)".into()),
                ));
                continue;
            }
        };
        let prepare_cmd = opts
            .prepare_cmd
            .clone()
            .or_else(|| detected.as_ref().and_then(|d| d.prepare.clone()))
            .filter(|p| !p.trim().is_empty() && p.trim() != "none");
        candidates += 1;
        let mut e = entry(c, "failed_oracle", None);
        e.files = cand.files;
        e.lines = cand.lines;
        e.test_cmd = Some(test_cmd.clone());
        let mut all_tests = cand.test_files.clone();
        all_tests.extend(cand.removed_tests.iter().cloned());
        progress(&format!(
            "verifying {} {} ({test_cmd})",
            &c.sha[..c.sha.len().min(10)],
            c.subject
        ));
        match oracle(
            env,
            &repo,
            &c.sha,
            &c.parents[0],
            &all_tests,
            &test_cmd,
            prepare_cmd.as_deref(),
            opts.runs,
        ) {
            Ok(()) => {}
            Err(reason) => {
                progress(&format!("  dropped: {reason}"));
                e.reason = Some(reason);
                entries.push(e);
                continue;
            }
        }
        let touched_bytes = changes
            .iter()
            .filter(|ch| select::classify(&ch.path) != select::PathKind::Ignored)
            .map(|ch| git::file_size(&repo, &c.sha, &ch.path))
            .sum();
        let mut task = ProveTask {
            id: uuid::Uuid::now_v7().simple().to_string(),
            repo: repo_key.clone(),
            commit_sha: c.sha.clone(),
            parent_sha: c.parents[0].clone(),
            files: cand.files,
            lines: cand.lines,
            touched_bytes,
            test_files: all_tests,
            test_cmd,
            prepare_cmd,
            verified_at_ms: now_ms(),
            dropped: false,
        };
        if let Some(st) = store {
            task = st.upsert_prove_task(&task)?;
        }
        progress("  ok: fails on the parent, passes on the commit");
        e.status = "task".into();
        e.task_id = Some(task.id.clone());
        entries.push(e);
        tasks.push(TaskView { task, prompt: msg });
    }
    let too_few = tasks.len() < crate::MIN_TASKS;
    Ok(ScanReport {
        repo: repo_key,
        sandbox: env.sandbox.name().into(),
        examined: entries.len(),
        candidates,
        tasks,
        entries,
        too_few,
    })
}

/// Oracle check: the commit passes `runs` times, the parent with the commit's
/// tests fails `runs` times. `Err` = drop reason.
#[allow(clippy::too_many_arguments)]
fn oracle(
    env: Env<'_>,
    repo: &Path,
    sha: &str,
    parent: &str,
    test_files: &[String],
    test_cmd: &str,
    prepare: Option<&str>,
    runs: u32,
) -> std::result::Result<(), String> {
    let ws = grade::snapshot(env, repo, sha, None, prepare)
        .map_err(|e| format!("commit snapshot: {e}"))?;
    for i in 0..runs.max(1) {
        let out = grade::run_tests(env, &ws, test_cmd).map_err(|e| e.to_string())?;
        if !out.success() {
            return Err(if i == 0 {
                format!(
                    "tests do not pass on the commit ({}): {}",
                    grade::describe(&out),
                    grade::tail(&out.output, 300)
                )
            } else {
                "flaky: tests passed, then failed on the commit".into()
            });
        }
    }
    drop(ws);
    let overlay = Overlay {
        commit_sha: sha,
        test_files,
    };
    let ws = grade::snapshot(env, repo, parent, Some(overlay), prepare)
        .map_err(|e| format!("parent snapshot: {e}"))?;
    for i in 0..runs.max(1) {
        let out = grade::run_tests(env, &ws, test_cmd).map_err(|e| e.to_string())?;
        if out.success() {
            return Err(if i == 0 {
                "the commit's tests already pass on the parent".into()
            } else {
                "flaky: tests failed, then passed on the parent".into()
            });
        }
    }
    Ok(())
}
