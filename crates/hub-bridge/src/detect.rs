//! Locate a vendor CLI on `PATH` and read its version.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;

/// Directories searched before `PATH` (same syntax as `PATH`). Lets tests and unusual
/// installs put a specific CLI first without changing the system `PATH`.
pub const PATH_ENV: &str = "NINEAIHUB_BRIDGE_PATH";

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// Detection result for one CLI.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Detection {
    /// Resolved executable, if found.
    pub path: Option<String>,
    /// First line of `<cli> --version`, if it ran.
    pub version: Option<String>,
    /// Why detection failed, if it did.
    pub error: Option<String>,
}

impl Detection {
    pub fn found(&self) -> bool {
        self.path.is_some()
    }
}

/// [`PATH_ENV`] directories, then `PATH`.
pub fn search_path() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in [PATH_ENV, "PATH"] {
        if let Some(v) = std::env::var_os(var) {
            dirs.extend(std::env::split_paths(&v).filter(|p| !p.as_os_str().is_empty()));
        }
    }
    dirs
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

/// Candidate file names for `command` (Windows adds `PATHEXT` extensions; npm installs
/// `claude.cmd`).
fn candidates(command: &str) -> Vec<String> {
    let mut v = vec![command.to_string()];
    if cfg!(windows) && Path::new(command).extension().is_none() {
        let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        for e in exts.split(';').filter(|e| !e.is_empty()) {
            v.push(format!("{command}{}", e.to_ascii_lowercase()));
        }
    }
    v
}

/// Resolve `command` against `dirs`. A command containing a path separator is checked
/// as-is (absolute or relative to the current directory).
pub fn find_program(command: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    let has_sep = command.contains('/') || (cfg!(windows) && command.contains('\\'));
    if has_sep {
        return candidates(command)
            .into_iter()
            .map(PathBuf::from)
            .find(|p| is_executable(p));
    }
    for d in dirs {
        for name in candidates(command) {
            let p = d.join(name);
            if is_executable(&p) {
                return Some(p);
            }
        }
    }
    None
}

/// Find `command` (see [`find_program`]) and run `<path> --version`.
pub async fn detect(command: &str, dirs: &[PathBuf]) -> Detection {
    let Some(path) = find_program(command, dirs) else {
        return Detection {
            error: Some(format!("`{command}` was not found on PATH")),
            ..Default::default()
        };
    };
    let mut cmd = tokio::process::Command::new(&path);
    cmd.arg("--version")
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = match cmd.spawn() {
        Ok(child) => tokio::time::timeout(VERSION_TIMEOUT, child.wait_with_output()).await,
        Err(e) => {
            return Detection {
                path: Some(path.display().to_string()),
                version: None,
                error: Some(format!("cannot run {}: {e}", path.display())),
            }
        }
    };
    let (version, error) = match out {
        Err(_) => (None, Some("`--version` timed out".to_string())),
        Ok(Err(e)) => (None, Some(format!("`--version` failed: {e}"))),
        Ok(Ok(o)) => {
            let text = String::from_utf8_lossy(&o.stdout);
            let line = text
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(|l| l.chars().take(120).collect::<String>());
            if o.status.success() {
                (line, None)
            } else {
                (line, Some(format!("`--version` exited with {}", o.status)))
            }
        }
    };
    Detection {
        path: Some(path.display().to_string()),
        version,
        error,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[tokio::test]
    async fn finds_first_on_path_and_reads_version() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        script(a.path(), "claude", "echo '2.1.999 (Claude Code)'");
        script(b.path(), "claude", "echo 'shadowed'");
        // Not executable: skipped.
        std::fs::write(a.path().join("codex"), "x").unwrap();
        let dirs = vec![a.path().to_path_buf(), b.path().to_path_buf()];
        let d = detect("claude", &dirs).await;
        assert_eq!(d.version.as_deref(), Some("2.1.999 (Claude Code)"));
        assert!(d.path.unwrap().starts_with(&a.path().display().to_string()));
        assert!(d.error.is_none());
        let missing = detect("codex", &dirs).await;
        assert!(!missing.found());
        assert!(missing.error.unwrap().contains("not found"));
        // Absolute path bypasses PATH.
        let abs = b.path().join("claude").display().to_string();
        assert_eq!(detect(&abs, &[]).await.version.as_deref(), Some("shadowed"));
    }
}
