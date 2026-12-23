//! Synthetic git repositories for Prove tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

pub fn commit(dir: &Path, msg: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", msg]);
    git(dir, &["rev-parse", "HEAD"])
}

/// Test runner: every `tests/*_test.sh` must exit 0.
pub const RUNNER: &str = "#!/bin/sh\nset -e\nfor t in tests/*_test.sh; do sh \"$t\"; done\n";
pub const TEST_CMD: &str = "sh tests/run.sh";

/// Shell repo with one commit of each kind. Returns (dir, commit shas by name).
pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub shas: std::collections::BTreeMap<&'static str, String>,
}

impl Fixture {
    pub fn path(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }
}

pub fn shell_repo() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    git(d, &["init", "-q"]);
    let mut shas = std::collections::BTreeMap::new();
    write(d, "src/greet.sh", "echo hello\n");
    write(d, "tests/run.sh", RUNNER);
    write(
        d,
        "tests/greet_test.sh",
        "test \"$(sh src/greet.sh)\" = hello\n",
    );
    shas.insert("root", commit(d, "Initial greeter with its test runner"));

    // A good task: new source + a test that fails without it.
    write(d, "src/bye.sh", "echo goodbye\n");
    write(
        d,
        "tests/bye_test.sh",
        "test \"$(sh src/bye.sh)\" = goodbye\n",
    );
    shas.insert("good", commit(d, "Add a farewell command to the greeter"));

    write(d, "README.md", "Usage: sh src/greet.sh\n");
    shas.insert("docs", commit(d, "Document how to run the greeter"));

    write(d, "src/greet.sh", "echo hello\n# comment\n");
    shas.insert(
        "src_only",
        commit(d, "Comment the greeting script for clarity"),
    );

    write(d, "tests/greet2_test.sh", "sh src/greet.sh >/dev/null\n");
    shas.insert("tests_only", commit(d, "Add a smoke test for the greeting"));

    // Test already passes on the parent.
    write(d, "src/greet.sh", "echo hello\n# shout support later\n");
    write(
        d,
        "tests/shout_test.sh",
        "test \"$(sh src/greet.sh)\" = hello\n",
    );
    shas.insert(
        "passes_on_parent",
        commit(d, "Prepare the greeter for a shout option"),
    );

    // Secret in the diff.
    write(
        d,
        "src/deploy.sh",
        "KEY=AKIAABCDEFGHIJKLMNOP\necho deploy\n",
    );
    write(d, "tests/deploy_test.sh", "sh src/deploy.sh >/dev/null\n");
    shas.insert(
        "secret",
        commit(d, "Add the deploy helper with its credentials"),
    );
    write(d, "src/deploy.sh", "echo deploy\n");
    shas.insert(
        "unsecret",
        commit(d, "Remove the hard-coded deploy credentials now"),
    );

    write(d, "src/x.sh", "echo x\n");
    write(d, "tests/x_test.sh", "sh src/x.sh\n");
    shas.insert("wip", commit(d, "wip"));

    // Tests fail on the commit itself.
    write(d, "src/count.sh", "echo 1\n");
    write(
        d,
        "tests/count_test.sh",
        "test \"$(sh src/count.sh)\" = 2\n",
    );
    shas.insert(
        "broken",
        commit(d, "Add a counter that prints the number two"),
    );

    // Another good task (on top of the broken one: fix it).
    write(d, "src/count.sh", "echo 2\n");
    write(
        d,
        "tests/count_test.sh",
        "set -e\ntest \"$(sh src/count.sh)\" = 2\ntest -n ok\n",
    );
    shas.insert("good2", commit(d, "Fix the counter so it prints two again"));

    Fixture { dir, shas }
}
