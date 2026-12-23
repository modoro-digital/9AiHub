//! Snapshots (export + test overlay + prepare + baseline) and grading
//! (ADR-016 §6): apply an attempt's patch to a fresh export of the parent,
//! overwrite the commit's test files, run the original test command offline.

use std::path::Path;

use crate::sandbox::{Limits, RunOutput, RunSpec, Sandbox, Workspace};
use crate::{git, ProveError, Result};

/// The commit's test files, written over a snapshot.
#[derive(Debug, Clone, Copy)]
pub struct Overlay<'a> {
    pub commit_sha: &'a str,
    /// Every test path the commit changed; deleted at the commit = deleted here.
    pub test_files: &'a [String],
}

/// Where snapshots live and which cache their commands use.
#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub sandbox: &'a dyn Sandbox,
    /// Base dir for workspaces (`<data>/prove/work`).
    pub work: &'a Path,
    /// Dependency/build cache for this kind of command.
    pub cache: &'a Path,
    pub limits: Limits,
    /// Reuse a fixed workspace path of this name (see [`Workspace::slot`]).
    pub slot: Option<&'a str>,
}

/// Write (or delete) the commit's test files in `dir`. The tree may hold
/// model-written symlinks: an existing entry is removed (never written
/// through), and the parent must resolve inside `dir`.
pub fn apply_overlay(repo: &Path, dir: &Path, o: Overlay<'_>) -> Result<()> {
    for rel in o.test_files {
        if !safe_relative(rel) {
            return Err(ProveError::Other(format!("unsafe test path {rel}")));
        }
        let dest = dir.join(rel);
        if let Ok(meta) = std::fs::symlink_metadata(&dest) {
            if meta.is_dir() && !meta.file_type().is_symlink() {
                std::fs::remove_dir_all(&dest)?;
            } else {
                std::fs::remove_file(&dest)?;
            }
        }
        let Some(bytes) = git::show_file(repo, o.commit_sha, rel)? else {
            continue;
        };
        let parent_rel = Path::new(rel)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let parent = crate::agent::confine(dir, &parent_rel)
            .map_err(|e| ProveError::Other(format!("test path {rel}: {e}")))?;
        std::fs::create_dir_all(&parent)?;
        crate::agent::confine(dir, &parent_rel)
            .map_err(|e| ProveError::Other(format!("test path {rel}: {e}")))?;
        std::fs::write(&dest, bytes)?;
    }
    Ok(())
}

/// Relative, no `..`, not inside `.git`.
pub fn safe_relative(p: &str) -> bool {
    let path = Path::new(p);
    !p.is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        && path
            .components()
            .next()
            .is_some_and(|c| c.as_os_str() != ".git")
}

/// Export `sha`, optionally overlay tests, run the prepare step (network on),
/// then `git init` + baseline commit.
pub fn snapshot(
    env: Env<'_>,
    repo: &Path,
    sha: &str,
    overlay: Option<Overlay<'_>>,
    prepare: Option<&str>,
) -> Result<Workspace> {
    let ws = match env.slot {
        Some(name) => Workspace::export_slot(env.work, name, repo, sha)?,
        None => Workspace::export(env.work, repo, sha)?,
    };
    if let Some(o) = overlay {
        apply_overlay(repo, &ws.src(), o)?;
    }
    if let Some(cmd) = prepare.filter(|c| !c.trim().is_empty()) {
        let out = env.sandbox.run(&RunSpec {
            ws: &ws,
            cmd,
            network: true,
            cache: env.cache,
            limits: env.limits,
        })?;
        if !out.success() {
            return Err(ProveError::Sandbox(format!(
                "prepare `{cmd}` failed ({}): {}",
                describe(&out),
                tail(&out.output, 600)
            )));
        }
    }
    git::init_baseline(&ws.git_dir(), &ws.src())?;
    Ok(ws)
}

/// Run the test command offline in `ws`.
pub fn run_tests(env: Env<'_>, ws: &Workspace, test_cmd: &str) -> Result<RunOutput> {
    env.sandbox.run(&RunSpec {
        ws,
        cmd: test_cmd,
        network: false,
        cache: env.cache,
        limits: env.limits,
    })
}

/// `exit 1`, `timeout after 600s`, …
pub fn describe(out: &RunOutput) -> String {
    if out.timed_out {
        format!("timeout after {}s", out.duration.as_secs())
    } else {
        match out.exit_code {
            Some(c) => format!("exit {c}"),
            None => "killed".into(),
        }
    }
}

/// Last `n` bytes (on a char boundary).
pub fn tail(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s.trim();
    }
    let mut i = s.len() - n;
    while !s.is_char_boundary(i) {
        i += 1;
    }
    s[i..].trim()
}

/// Grade outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail(String),
    Timeout,
}

impl Verdict {
    pub fn outcome(&self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail(_) => "fail",
            Verdict::Timeout => "timeout",
        }
    }
}

/// What grading needs to know about the task.
#[derive(Debug, Clone, Copy)]
pub struct GradeTask<'a> {
    pub repo: &'a Path,
    pub commit_sha: &'a str,
    pub parent_sha: &'a str,
    pub test_files: &'a [String],
    pub test_cmd: &'a str,
    pub prepare_cmd: Option<&'a str>,
}

/// Grade a patch: fresh parent snapshot → `git apply` → test overlay → tests.
pub fn grade(env: Env<'_>, task: GradeTask<'_>, patch: &str) -> Result<Verdict> {
    let ws = snapshot(env, task.repo, task.parent_sha, None, task.prepare_cmd)?;
    if let Err(e) = git::apply_patch(&ws.git_dir(), &ws.src(), patch) {
        return Ok(Verdict::Fail(format!("patch does not apply: {e}")));
    }
    apply_overlay(
        task.repo,
        &ws.src(),
        Overlay {
            commit_sha: task.commit_sha,
            test_files: task.test_files,
        },
    )?;
    let out = run_tests(env, &ws, task.test_cmd)?;
    let v = if out.timed_out {
        Verdict::Timeout
    } else if out.success() {
        Verdict::Pass
    } else {
        Verdict::Fail(describe(&out))
    };
    ws.close()?;
    Ok(v)
}
