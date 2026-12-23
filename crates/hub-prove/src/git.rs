//! Thin wrapper over the `git` CLI (no libgit2/gix dependency). Every call runs
//! with the user's global and system git config disabled, so hooks, aliases,
//! credential helpers and templates never take part.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{ProveError, Result};

/// A `git` command for `repo` with config isolation.
pub fn cmd(repo: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-C")
        .arg(repo)
        .args(["-c", "core.hooksPath=/dev/null", "-c", "core.quotepath=off"])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null());
    c
}

fn null_device() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

/// Run and return stdout as bytes; error with stderr on failure.
pub fn run_bytes(mut c: Command) -> Result<Vec<u8>> {
    let out = c
        .output()
        .map_err(|e| ProveError::Git(format!("cannot run git: {e}")))?;
    if !out.status.success() {
        return Err(ProveError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(out.stdout)
}

pub fn run(c: Command) -> Result<String> {
    Ok(String::from_utf8_lossy(&run_bytes(c)?).into_owned())
}

/// Canonical top-level directory of the repository containing `path`.
pub fn toplevel(path: &Path) -> Result<PathBuf> {
    let mut c = cmd(path);
    c.args(["rev-parse", "--show-toplevel"]);
    let top = run(c)?;
    let p = PathBuf::from(top.trim());
    Ok(p.canonicalize().unwrap_or(p))
}

/// One commit from `git log`.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitInfo {
    pub sha: String,
    pub parents: Vec<String>,
    pub time: i64,
    pub subject: String,
}

/// Newest-first commits of HEAD (merges excluded), at most `limit`.
pub fn log(repo: &Path, limit: usize, since: Option<&str>) -> Result<Vec<CommitInfo>> {
    let mut c = cmd(repo);
    c.args([
        "log",
        "--no-merges",
        "--format=%H%x1f%P%x1f%ct%x1f%s%x1e",
        &format!("-n{limit}"),
    ]);
    if let Some(s) = since.filter(|s| !s.trim().is_empty()) {
        c.arg(format!("--since={s}"));
    }
    c.arg("HEAD");
    let out = run(c)?;
    Ok(out
        .split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches('\n');
            if rec.trim().is_empty() {
                return None;
            }
            let mut f = rec.splitn(4, '\x1f');
            let sha = f.next()?.trim().to_string();
            let parents = f.next()?.split_whitespace().map(str::to_string).collect();
            let time = f.next()?.trim().parse().unwrap_or(0);
            let subject = f.next().unwrap_or("").trim().to_string();
            Some(CommitInfo {
                sha,
                parents,
                time,
                subject,
            })
        })
        .collect())
}

/// Full commit message.
pub fn message(repo: &Path, sha: &str) -> Result<String> {
    let mut c = cmd(repo);
    c.args(["log", "-1", "--format=%B", sha]);
    Ok(run(c)?.trim().to_string())
}

/// One changed path of a commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: String,
    /// `None` for binary files.
    pub added: Option<u32>,
    pub deleted: Option<u32>,
    /// The file no longer exists at the commit.
    pub removed: bool,
}

/// Changed files of `sha` against its first parent (renames not followed, so a
/// rename shows as delete + add).
pub fn changes(repo: &Path, sha: &str) -> Result<Vec<Change>> {
    let mut c = cmd(repo);
    c.args([
        "diff-tree",
        "--no-commit-id",
        "-r",
        "--no-renames",
        "--numstat",
        "-z",
        &format!("{sha}^"),
        sha,
    ]);
    let out = run(c)?;
    let mut stat = Vec::new();
    for rec in out.split('\0').filter(|r| !r.is_empty()) {
        let mut f = rec.splitn(3, '\t');
        let (Some(a), Some(d), Some(p)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        stat.push(Change {
            path: p.to_string(),
            added: a.parse().ok(),
            deleted: d.parse().ok(),
            removed: false,
        });
    }
    let mut c = cmd(repo);
    c.args([
        "diff-tree",
        "--no-commit-id",
        "-r",
        "--no-renames",
        "--diff-filter=D",
        "--name-only",
        "-z",
        &format!("{sha}^"),
        sha,
    ]);
    let removed: Vec<String> = run(c)?
        .split('\0')
        .filter(|r| !r.is_empty())
        .map(str::to_string)
        .collect();
    for ch in &mut stat {
        ch.removed = removed.contains(&ch.path);
    }
    Ok(stat)
}

/// Unified diff of `sha` against its first parent (text only; used for the secret scan).
pub fn diff(repo: &Path, sha: &str) -> Result<String> {
    let mut c = cmd(repo);
    c.args([
        "diff",
        "--no-color",
        "--no-ext-diff",
        &format!("{sha}^"),
        sha,
    ]);
    run(c)
}

/// Blob contents of `path` at `sha` (`None` when the path does not exist there).
pub fn show_file(repo: &Path, sha: &str, path: &str) -> Result<Option<Vec<u8>>> {
    let mut c = cmd(repo);
    c.args(["cat-file", "blob", &format!("{sha}:{path}")]);
    match run_bytes(c) {
        Ok(b) => Ok(Some(b)),
        Err(_) => Ok(None),
    }
}

/// Size in bytes of `path` at `sha` (0 when absent).
pub fn file_size(repo: &Path, sha: &str, path: &str) -> u64 {
    let mut c = cmd(repo);
    c.args(["cat-file", "-s", &format!("{sha}:{path}")]);
    run(c).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

/// Paths in the tree of `sha` (for test-command detection).
pub fn ls_tree(repo: &Path, sha: &str) -> Result<Vec<String>> {
    let mut c = cmd(repo);
    c.args(["ls-tree", "-r", "--name-only", "-z", sha]);
    Ok(run(c)?
        .split('\0')
        .filter(|r| !r.is_empty())
        .map(str::to_string)
        .collect())
}

/// Export the tree of `sha` into the empty directory `dest`: `git archive | tar -xm`.
/// No `.git` is copied, so later history is unreachable. `-m` gives every file a
/// fresh mtime (build caches must not mistake one export for another).
pub fn export(repo: &Path, sha: &str, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    let mut archive = cmd(repo);
    archive
        .args(["archive", "--format=tar", sha])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut archive = archive
        .spawn()
        .map_err(|e| ProveError::Git(format!("cannot run git archive: {e}")))?;
    let stdout = archive
        .stdout
        .take()
        .ok_or_else(|| ProveError::Git("git archive: no stdout".into()))?;
    let tar = Command::new("tar")
        .arg("-xmf")
        .arg("-")
        .arg("-C")
        .arg(dest)
        .stdin(stdout)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| ProveError::Git(format!("cannot run tar: {e}")))?;
    let a = archive
        .wait_with_output()
        .map_err(|e| ProveError::Git(format!("git archive: {e}")))?;
    if !a.status.success() {
        return Err(ProveError::Git(format!(
            "git archive {sha}: {}",
            String::from_utf8_lossy(&a.stderr).trim()
        )));
    }
    if !tar.status.success() {
        return Err(ProveError::Git(format!(
            "tar: {}",
            String::from_utf8_lossy(&tar.stderr).trim()
        )));
    }
    Ok(())
}

/// A `git` command for a workspace: the git dir lives **outside** the tree the
/// sandbox can write (`<ws>/meta.git`), so nothing the model does can plant
/// config (`core.fsmonitor`, filters, hooks) that the host-side git would run.
pub fn ws_cmd(git_dir: &Path, work: &Path) -> Command {
    let mut c = cmd(work);
    c.arg("--git-dir")
        .arg(git_dir)
        .arg("--work-tree")
        .arg(work)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.symlinks=true",
        ]);
    c
}

/// `git init` + one baseline commit of everything not ignored, with a fixed
/// identity and no templates. The attempt's diff is taken against it.
pub fn init_baseline(git_dir: &Path, work: &Path) -> Result<()> {
    let mut c = cmd(work);
    c.arg("init")
        .args(["-q", "--template=", "-b", "prove", "--separate-git-dir"])
        .arg(git_dir)
        .arg(work);
    run(c)?;
    // `--separate-git-dir` leaves a `.git` file pointing at it; the sandbox must
    // not see where the git dir is, and the host never needs the file.
    let _ = std::fs::remove_file(work.join(".git"));
    let mut c = ws_cmd(git_dir, work);
    c.args(["add", "-A"]);
    run(c)?;
    let mut c = ws_cmd(git_dir, work);
    c.args([
        "-c",
        "user.name=9aihub-prove",
        "-c",
        "user.email=prove@localhost",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "--no-verify",
        "--allow-empty",
        "-m",
        "baseline",
    ]);
    run(c)?;
    Ok(())
}

/// Everything changed since the baseline, untracked files included, as a binary-safe patch.
pub fn workspace_patch(git_dir: &Path, work: &Path) -> Result<String> {
    let mut c = ws_cmd(git_dir, work);
    c.args(["add", "-A"]);
    run(c)?;
    let mut c = ws_cmd(git_dir, work);
    c.args([
        "diff",
        "--cached",
        "--binary",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "HEAD",
    ]);
    run(c)
}

/// Apply `patch` to a baseline workspace. Empty patches are a no-op. `git apply`
/// refuses paths that go through a symlink.
pub fn apply_patch(git_dir: &Path, work: &Path, patch: &str) -> Result<()> {
    if patch.trim().is_empty() {
        return Ok(());
    }
    let mut c = ws_cmd(git_dir, work);
    c.args(["apply", "--whitespace=nowarn", "--binary", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = c
        .spawn()
        .map_err(|e| ProveError::Git(format!("cannot run git apply: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(patch.as_bytes())?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| ProveError::Git(format!("git apply: {e}")))?;
    if !out.status.success() {
        return Err(ProveError::Git(format!(
            "git apply: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}
