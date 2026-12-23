//! `prove scan` on synthetic repositories: selection rules and the oracle check.

#![cfg(unix)]

mod common;

use common::*;
use hub_prove::grade::Env;
use hub_prove::sandbox::{Limits, LocalSandbox};
use hub_prove::scan::{scan, ScanOptions};
use std::time::Duration;

fn limits() -> Limits {
    Limits {
        timeout: Duration::from_secs(60),
        output_limit: 64 * 1024,
    }
}

#[test]
fn scan_selection_rules_on_a_shell_repo() {
    let fx = shell_repo();
    let data = tempfile::tempdir().unwrap();
    let work = data.path().join("work");
    let cache = data.path().join("cache");
    let store = hub_store::Store::open_in_memory().unwrap();
    let env = Env {
        sandbox: &LocalSandbox,
        work: &work,
        cache: &cache,
        limits: limits(),
        slot: None,
    };
    let mut opts = ScanOptions::new(fx.path());
    opts.test_cmd = Some(TEST_CMD.into());
    let mut log = Vec::new();
    let r = scan(&opts, env, Some(&store), &mut |l| log.push(l.to_string())).unwrap();

    let status = |name: &str| {
        let sha = &fx.shas[name];
        let e = r
            .entries
            .iter()
            .find(|e| &e.sha == sha)
            .unwrap_or_else(|| panic!("{name} missing"));
        (e.status.clone(), e.reason.clone().unwrap_or_default())
    };
    assert_eq!(status("good").0, "task");
    assert_eq!(status("good2").0, "task");
    let (s, why) = status("broken");
    assert_eq!(s, "failed_oracle");
    assert!(why.contains("do not pass on the commit"), "{why}");
    let (s, why) = status("passes_on_parent");
    assert_eq!(s, "failed_oracle");
    assert!(why.contains("already pass on the parent"), "{why}");
    assert!(status("secret").1.contains("secret"));
    assert!(status("wip").1.contains("short"));
    assert!(status("docs").1.contains("no test"));
    assert!(status("src_only").1.contains("no test"));
    assert!(status("tests_only").1.contains("no source"));
    assert!(status("root").1.contains("root"));

    assert_eq!(r.tasks.len(), 2);
    assert!(r.too_few, "fewer than 5 tasks must be reported");
    assert_eq!(r.candidates, 4);
    // Prompt = full commit message, saved tasks carry the test files.
    let t = r
        .tasks
        .iter()
        .find(|t| t.task.commit_sha == fx.shas["good"])
        .unwrap();
    assert_eq!(t.prompt, "Add a farewell command to the greeter");
    assert_eq!(t.task.test_files, vec!["tests/bye_test.sh".to_string()]);
    assert_eq!(t.task.parent_sha, fx.shas["root"]);
    let saved = store.list_prove_tasks(&r.repo).unwrap();
    assert_eq!(saved.len(), 2);
    // Re-scanning keeps ids (upsert on repo + commit).
    let r2 = scan(&opts, env, Some(&store), &mut |_| {}).unwrap();
    assert_eq!(store.list_prove_tasks(&r.repo).unwrap().len(), 2);
    assert_eq!(r2.tasks[0].task.id, r.tasks[0].task.id);
    // Every workspace was removed.
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
    // The user's repository was not touched.
    assert_eq!(git(&fx.path(), &["status", "--porcelain"]), "");
}

#[test]
fn scan_limit_and_max_tasks() {
    let fx = shell_repo();
    let data = tempfile::tempdir().unwrap();
    let (work, cache) = (data.path().join("w"), data.path().join("c"));
    let env = Env {
        sandbox: &LocalSandbox,
        work: &work,
        cache: &cache,
        limits: limits(),
        slot: None,
    };
    let mut opts = ScanOptions::new(fx.path());
    opts.test_cmd = Some(TEST_CMD.into());
    opts.max_tasks = 1;
    let r = scan(&opts, env, None, &mut |_| {}).unwrap();
    assert_eq!(r.tasks.len(), 1);
    assert_eq!(r.tasks[0].task.commit_sha, fx.shas["good2"]);
    opts.max_tasks = 10;
    opts.limit = 2;
    let r = scan(&opts, env, None, &mut |_| {}).unwrap();
    assert_eq!(r.examined, 2);
}

#[test]
fn flaky_tests_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    git(d, &["init", "-q"]);
    write(d, "src/a.sh", "echo a\n");
    write(d, "tests/run.sh", RUNNER);
    commit(d, "Initial script and its test runner");
    // Passes the first time, fails the second (a counter outside the repo copy).
    let counter = tempfile::tempdir().unwrap();
    let c = counter.path().join("n");
    write(d, "src/b.sh", "echo b\n");
    write(
        d,
        "tests/b_test.sh",
        &format!(
            "n=$(cat {c} 2>/dev/null || echo 0); n=$((n+1)); echo $n > {c}; test -f src/b.sh && test $n -lt 2\n",
            c = c.display()
        ),
    );
    commit(d, "Add the b script with a flaky test");
    let data = tempfile::tempdir().unwrap();
    let (work, cache) = (data.path().join("w"), data.path().join("c"));
    let env = Env {
        sandbox: &LocalSandbox,
        work: &work,
        cache: &cache,
        limits: limits(),
        slot: None,
    };
    let mut opts = ScanOptions::new(d.to_path_buf());
    opts.test_cmd = Some(TEST_CMD.into());
    let r = scan(&opts, env, None, &mut |_| {}).unwrap();
    assert!(r.tasks.is_empty());
    let e = &r.entries[0];
    assert!(e.reason.as_deref().unwrap_or("").contains("flaky"), "{e:?}");
}

/// A tiny cargo crate: detection picks `cargo test -p demo`, the oracle runs it.
#[test]
fn cargo_task_is_detected_and_verified() {
    if std::process::Command::new("cargo")
        .arg("--version")
        .output()
        .map(|o| !o.status.success())
        .unwrap_or(true)
    {
        eprintln!("cargo not available; skipping");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    git(d, &["init", "-q"]);
    write(
        d,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    );
    write(d, ".gitignore", "/target\n");
    write(
        d,
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );
    write(
        d,
        "tests/math.rs",
        "#[test]\nfn adds() { assert_eq!(demo::add(2, 2), 4); }\n",
    );
    commit(d, "Start the demo crate with addition");
    write(
        d,
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\npub fn mul(a: i32, b: i32) -> i32 { a * b }\n",
    );
    write(
        d,
        "tests/math.rs",
        "#[test]\nfn adds() { assert_eq!(demo::add(2, 2), 4); }\n#[test]\nfn muls() { assert_eq!(demo::mul(3, 4), 12); }\n",
    );
    let sha = commit(d, "Add multiplication to the demo crate");
    let data = tempfile::tempdir().unwrap();
    let (work, cache) = (data.path().join("w"), data.path().join("c"));
    let env = Env {
        sandbox: &LocalSandbox,
        work: &work,
        cache: &cache,
        limits: Limits {
            timeout: Duration::from_secs(300),
            output_limit: 64 * 1024,
        },
        slot: Some("oracle"),
    };
    let r = scan(&ScanOptions::new(d.to_path_buf()), env, None, &mut |_| {}).unwrap();
    let e = r.entries.iter().find(|e| e.sha == sha).unwrap();
    assert_eq!(e.status, "task", "{e:?}");
    assert_eq!(e.test_cmd.as_deref(), Some("cargo test --quiet -p demo"));
    assert_eq!(
        r.tasks[0].task.prepare_cmd.as_deref(),
        Some("cargo fetch --quiet")
    );
}
