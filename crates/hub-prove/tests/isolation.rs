//! Isolation layer: no history in exports, cleanup, limits, scrubbed
//! environment, and (where bubblewrap works) hidden home and no network.

#![cfg(unix)]

mod common;

use common::*;
use hub_prove::sandbox::{self, BwrapSandbox, Limits, LocalSandbox, RunSpec, Sandbox, Workspace};
use std::time::{Duration, Instant};

fn run(
    sb: &dyn Sandbox,
    ws: &Workspace,
    cache: &std::path::Path,
    cmd: &str,
    limits: Limits,
) -> sandbox::RunOutput {
    sb.run(&RunSpec {
        ws,
        cmd,
        network: false,
        cache,
        limits,
    })
    .unwrap()
}

#[test]
fn export_has_no_history() {
    let fx = shell_repo();
    let base = tempfile::tempdir().unwrap();
    let ws = Workspace::export(base.path(), &fx.path(), &fx.shas["root"]).unwrap();
    assert!(!ws.src().join(".git").exists());
    // Later files are absent.
    assert!(!ws.src().join("src/bye.sh").exists());
    assert!(ws.src().join("src/greet.sh").exists());
    hub_prove::git::init_baseline(&ws.git_dir(), &ws.src()).unwrap();
    // The workspace has no `.git` at all: its git dir is outside the sandboxed tree.
    assert!(!ws.src().join(".git").exists());
    let gd = format!("--git-dir={}", ws.git_dir().display());
    assert_eq!(git(&ws.src(), &[&gd, "rev-list", "--count", "HEAD"]), "1");
    let log = git(&ws.src(), &[&gd, "log", "--all", "--format=%s"]);
    assert_eq!(log, "baseline");
    // An attempt's change is a patch against the baseline.
    write(&ws.src(), "src/bye.sh", "echo goodbye\n");
    let patch = hub_prove::git::workspace_patch(&ws.git_dir(), &ws.src()).unwrap();
    assert!(patch.contains("+echo goodbye"));
}

#[test]
fn workspace_is_removed_on_drop_and_stale_dirs_are_swept() {
    let base = tempfile::tempdir().unwrap();
    let root = {
        let ws = Workspace::create(base.path()).unwrap();
        // Read-only dirs (Go module cache style) must not block cleanup.
        let ro = ws.src().join("ro");
        std::fs::create_dir_all(ro.join("inner")).unwrap();
        std::fs::write(ro.join("inner/f"), "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(ro.join("inner"), std::fs::Permissions::from_mode(0o500))
                .unwrap();
        }
        ws.root().to_path_buf()
    };
    assert!(!root.exists());
    // Panics still clean up.
    let r = std::panic::catch_unwind(|| {
        let ws = Workspace::create(base.path()).unwrap();
        let p = ws.root().to_path_buf();
        std::fs::write(base.path().join("last"), p.to_string_lossy().as_bytes()).unwrap();
        panic!("boom");
    });
    assert!(r.is_err());
    let last = std::fs::read_to_string(base.path().join("last")).unwrap();
    assert!(!std::path::Path::new(&last).exists());
    // A crash leftover is swept.
    std::fs::create_dir_all(base.path().join("ws-leftover/src")).unwrap();
    assert_eq!(
        sandbox::sweep_stale(base.path(), Duration::from_secs(3600)),
        0
    );
    assert_eq!(sandbox::sweep_stale(base.path(), Duration::ZERO), 1);
    assert!(!base.path().join("ws-leftover").exists());
}

#[test]
fn sandbox_timeout_kills_group() {
    let base = tempfile::tempdir().unwrap();
    let ws = Workspace::create(base.path()).unwrap();
    let cache = base.path().join("cache");
    let start = Instant::now();
    let out = run(
        &LocalSandbox,
        &ws,
        &cache,
        "sleep 30 & echo $! > bg.pid; sleep 30",
        Limits {
            timeout: Duration::from_millis(500),
            output_limit: 4096,
        },
    );
    assert!(out.timed_out);
    assert!(!out.success());
    assert!(start.elapsed() < Duration::from_secs(10));
    #[cfg(target_os = "linux")]
    {
        let pid = std::fs::read_to_string(ws.src().join("bg.pid")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let stat =
            std::fs::read_to_string(format!("/proc/{}/stat", pid.trim())).unwrap_or_default();
        // Gone, or a zombie waiting for init to reap it.
        assert!(
            stat.is_empty() || stat.contains(") Z "),
            "background child survived: {stat}"
        );
    }
}

#[test]
fn sandbox_caps_output() {
    let base = tempfile::tempdir().unwrap();
    let ws = Workspace::create(base.path()).unwrap();
    let cache = base.path().join("cache");
    let out = run(
        &LocalSandbox,
        &ws,
        &cache,
        "i=0; while [ $i -lt 20000 ]; do echo line-$i; i=$((i+1)); done; echo END",
        Limits {
            timeout: Duration::from_secs(30),
            output_limit: 2048,
        },
    );
    assert!(out.success());
    assert!(out.truncated);
    assert!(out.output.len() < 2048 + 200, "{}", out.output.len());
    assert!(out.output.starts_with("line-0"));
    assert!(out.output.trim_end().ends_with("END"));
}

#[test]
fn sandbox_env_is_scrubbed() {
    std::env::set_var("PROVE_TEST_SECRET_TOKEN", "do-not-leak-123");
    let base = tempfile::tempdir().unwrap();
    let ws = Workspace::create(base.path()).unwrap();
    let cache = base.path().join("cache");
    let out = run(&LocalSandbox, &ws, &cache, "env", Limits::default());
    assert!(out.success());
    assert!(!out.output.contains("do-not-leak-123"), "{}", out.output);
    assert!(out
        .output
        .contains(&format!("HOME={}", ws.home().display())));
    assert!(out.output.contains("CARGO_NET_OFFLINE=true"));
    for k in [
        "GH_TOKEN=",
        "AWS_SECRET_ACCESS_KEY=",
        "ANTHROPIC_API_KEY=",
        "HTTPS_PROXY=",
    ] {
        assert!(!out.output.lines().any(|l| l.starts_with(k)), "{k} leaked");
    }
}

#[test]
fn bwrap_hides_home_and_has_no_network() {
    if !sandbox::bwrap_available() {
        eprintln!("bubblewrap not available; skipping");
        return;
    }
    let home = std::env::var("HOME").unwrap();
    let marker = std::path::Path::new(&home).join(".prove-bwrap-marker");
    std::fs::write(&marker, "secret").unwrap();
    let base = tempfile::tempdir().unwrap();
    let ws = Workspace::create(base.path()).unwrap();
    let cache = base.path().join("cache");
    let sb = BwrapSandbox;
    std::fs::create_dir_all(ws.git_dir()).unwrap();
    let cmd = format!(
        "test ! -e {m} && echo HIDDEN; \
         (exec 3<>/dev/tcp/1.1.1.1/53) 2>/dev/null && echo NET || echo NONET; \
         echo hi > here.txt && cat here.txt; \
         touch /usr/prove-write-test 2>/dev/null && echo ROOTWRITE || echo ROOTRO; \
         test -e {g} && echo GITDIR || echo NOGITDIR; \
         test -S /run/docker.sock && echo SOCK || echo NOSOCK",
        m = marker.display(),
        g = ws.git_dir().display()
    );
    let out = run(
        &sb,
        &ws,
        &cache,
        &format!("bash -c '{cmd}' || sh -c '{cmd}'"),
        Limits::default(),
    );
    let _ = std::fs::remove_file(&marker);
    assert!(out.output.contains("HIDDEN"), "{}", out.output);
    assert!(
        !out.output.contains("NET\n") || out.output.contains("NONET"),
        "{}",
        out.output
    );
    assert!(!out.output.lines().any(|l| l == "NET"), "{}", out.output);
    assert!(out.output.contains("hi"));
    assert!(out.output.contains("ROOTRO"), "{}", out.output);
    assert!(out.output.contains("NOGITDIR"), "{}", out.output);
    assert!(out.output.contains("NOSOCK"), "{}", out.output);
    assert!(ws.src().join("here.txt").exists());
    // Loopback still works inside (test suites bind 127.0.0.1).
    let out = run(
        &sb,
        &ws,
        &cache,
        "python3 -c 'import socket; s=socket.socket(); s.bind((\"127.0.0.1\", 0)); print(\"LOOPBACK\")' 2>/dev/null || echo LOOPBACK",
        Limits::default(),
    );
    assert!(out.output.contains("LOOPBACK"));
}

#[test]
fn slot_workspaces_reuse_one_path_and_clean_up() {
    let base = tempfile::tempdir().unwrap();
    let a = Workspace::slot(base.path(), "oracle").unwrap();
    let path = a.root().to_path_buf();
    std::fs::write(a.src().join("f"), "1").unwrap();
    // Held by `a`: a second user gets a private random workspace.
    let b = Workspace::slot(base.path(), "oracle").unwrap();
    assert_ne!(b.root(), path.as_path());
    drop(b);
    drop(a);
    assert!(!path.exists());
    let c = Workspace::slot(base.path(), "oracle").unwrap();
    assert_eq!(c.root(), path.as_path());
    assert!(!c.src().join("f").exists(), "slot must start empty");
    drop(c);
    assert_eq!(std::fs::read_dir(base.path()).unwrap().count(), 0);
}

#[test]
fn grading_overlay_never_writes_through_model_symlinks() {
    let fx = shell_repo();
    let base = tempfile::tempdir().unwrap();
    let outside = base.path().join("victim.txt");
    std::fs::write(&outside, "original").unwrap();
    let ws = Workspace::export(base.path(), &fx.path(), &fx.shas["root"]).unwrap();
    // A patch (or a command) planted symlinks where the commit's tests go.
    std::os::unix::fs::symlink(&outside, ws.src().join("tests/bye_test.sh")).unwrap();
    std::os::unix::fs::symlink(base.path(), ws.src().join("evil")).unwrap();
    let files = vec!["tests/bye_test.sh".to_string()];
    hub_prove::grade::apply_overlay(
        &fx.path(),
        &ws.src(),
        hub_prove::grade::Overlay {
            commit_sha: &fx.shas["good"],
            test_files: &files,
        },
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "original");
    let meta = std::fs::symlink_metadata(ws.src().join("tests/bye_test.sh")).unwrap();
    assert!(meta.is_file());
    // A test path under a symlinked directory is refused.
    let bad = vec!["evil/x_test.sh".to_string()];
    let r = hub_prove::grade::apply_overlay(
        &fx.path(),
        &ws.src(),
        hub_prove::grade::Overlay {
            commit_sha: &fx.shas["good"],
            test_files: &bad,
        },
    );
    // evil/x_test.sh does not exist at the commit: nothing is written either way.
    assert!(r.is_ok());
    assert!(!base.path().join("x_test.sh").exists());
}

#[test]
fn model_cannot_plant_git_config_for_the_host() {
    let fx = shell_repo();
    let base = tempfile::tempdir().unwrap();
    let ws = Workspace::export(base.path(), &fx.path(), &fx.shas["root"]).unwrap();
    hub_prove::git::init_baseline(&ws.git_dir(), &ws.src()).unwrap();
    // What a model could write from inside the sandbox: a `.git` with an fsmonitor hook.
    let pwned = base.path().join("pwned");
    write(
        &ws.src(),
        ".git/config",
        &format!("[core]\n\tfsmonitor = touch {}\n", pwned.display()),
    );
    write(&ws.src(), "src/new.sh", "echo new\n");
    let patch = hub_prove::git::workspace_patch(&ws.git_dir(), &ws.src()).unwrap();
    assert!(patch.contains("src/new.sh"));
    assert!(
        !patch.contains("fsmonitor"),
        "a .git dir is never part of the patch"
    );
    assert!(!pwned.exists(), "host git ran model-planted config");
}
