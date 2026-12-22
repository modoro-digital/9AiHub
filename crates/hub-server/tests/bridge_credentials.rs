//! ADR-009 security contract: the CLI Bridge never opens vendor credential files.
//!
//! Runs the whole hub under a fake `HOME` holding decoy credential files with a canary
//! string, with fake CLIs found through `NINEAIHUB_BRIDGE_PATH` (first on PATH). Asserts
//! that the decoys' access times are unchanged (when the filesystem records atime) and
//! that the canary never shows up in what the hub sends to the CLI, in responses, in
//! the request log or in the database.
//!
//! One test per file: it changes process-wide environment variables.
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::Hub;
use hub_server::{start, ServerOptions};
use hub_store::Paths;
use serde_json::{json, Value};

const CANARY: &str = "CANARY-0d9f7c1e-do-not-read";

fn decoy(home: &Path, rel: &str) -> PathBuf {
    let p = home.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(
        &p,
        format!("{{\"accessToken\":\"{CANARY}\",\"refreshToken\":\"{CANARY}-r\"}}"),
    )
    .unwrap();
    // atime older than mtime, so even `relatime` mounts record the next read.
    let now = SystemTime::now();
    let times = std::fs::FileTimes::new()
        .set_accessed(now - Duration::from_secs(3 * 86_400))
        .set_modified(now - Duration::from_secs(86_400));
    std::fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_times(times)
        .unwrap();
    p
}

fn atime(p: &Path) -> SystemTime {
    std::fs::metadata(p).unwrap().accessed().unwrap()
}

#[tokio::test]
async fn bridge_never_opens_vendor_credentials() {
    let home = tempfile::tempdir().unwrap();
    let decoys: Vec<PathBuf> = [
        ".claude/.credentials.json",
        ".codex/auth.json",
        ".gemini/oauth_creds.json",
    ]
    .iter()
    .map(|r| decoy(home.path(), r))
    .collect();
    // Control file: does this filesystem record reads in atime at all?
    let control = decoy(home.path(), "control.json");
    let before: Vec<SystemTime> = decoys.iter().map(|p| atime(p)).collect();
    let _ = std::fs::read(&control).unwrap();
    let atime_works = atime(&control) != before[0] && atime(&control) > before[0];

    // Fake CLIs record their args, stdin and HOME, then print a fixture.
    let bin = tempfile::tempdir().unwrap();
    let rec = bin.path().join("rec");
    std::fs::create_dir(&rec).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../hub-bridge/tests/fixtures");
    for (name, fx) in [
        ("claude", "claude/success.jsonl"),
        ("codex", "codex/success.jsonl"),
        ("gemini", "gemini/success.jsonl"),
    ] {
        let p = bin.path().join(name);
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\n[ \"$1\" = --version ] && {{ echo 1.0.0; exit 0; }}\n\
                 echo \"$@\" >> '{r}/args'\ncat >> '{r}/stdin'\necho \"$HOME\" > '{r}/home'\n\
                 env >> '{r}/env'\ncat '{f}'\n",
                r = rec.display(),
                f = fixtures.join(fx).display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    std::env::set_var("HOME", home.path());
    std::env::set_var(hub_bridge::PATH_ENV, bin.path());
    std::env::set_var("NINEAIHUB_SECRETS", "file");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("config.toml"),
        "[bridges.claude-cli]\nenabled = true\n[bridges.codex-cli]\nenabled = true\n\
         [bridges.gemini-cli]\nenabled = true\n",
    )
    .unwrap();
    let handle = start(ServerOptions {
        paths: Paths::under(dir.path()),
        host: Some("127.0.0.1".into()),
        port: Some(0),
    })
    .await
    .expect("start");
    let hub = Hub {
        base: handle.base_url(),
        key: handle.api_key.clone(),
        admin: handle.admin_token.clone(),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        handle,
        dir,
    };

    // Detection, test, streaming and non-streaming requests through every bridge.
    let list: Value = hub.get("/api/bridges").await.json().await.unwrap();
    for b in list.as_array().unwrap() {
        let path = b["detected"]["path"].as_str().unwrap_or_default();
        assert!(path.starts_with(&bin.path().display().to_string()), "{b}");
    }
    let mut seen = list.to_string();
    for id in ["claude-cli", "codex-cli", "gemini-cli"] {
        let t: Value = hub
            .post(&format!("/api/bridges/{id}/test"), json!({}))
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(t["ok"], true, "{t}");
        seen.push_str(&t.to_string());
        for stream in [false, true] {
            let r = hub
                .anthropic(json!({"model": format!("{id}/default"), "max_tokens": 16,
                                  "stream": stream,
                                  "messages": [{"role": "user", "content": "hello"}]}))
                .await;
            assert_eq!(r.status(), 200, "{id}");
            seen.push_str(&r.text().await.unwrap());
        }
    }
    let logs = hub.logs(6).await;
    assert!(logs.iter().all(|l| l["billing"] == "subscription"));
    seen.push_str(&Value::Array(logs).to_string());
    hub.handle.shutdown().await;

    // The canary never left the decoy files.
    assert!(!seen.contains(CANARY), "canary in hub output");
    for f in ["args", "stdin", "env"] {
        let text = std::fs::read_to_string(rec.join(f)).unwrap();
        assert!(!text.contains(CANARY), "canary sent to the CLI via {f}");
    }
    let db = std::fs::read(hub.dir.path().join("9aihub.db")).unwrap();
    assert!(
        !db.windows(CANARY.len()).any(|w| w == CANARY.as_bytes()),
        "canary in the database"
    );
    // The CLI found its own login: it ran with the user's HOME.
    assert_eq!(
        std::fs::read_to_string(rec.join("home")).unwrap().trim(),
        home.path().display().to_string()
    );
    // Nobody opened the decoys.
    for (p, t) in decoys.iter().zip(&before) {
        if atime_works {
            assert_eq!(atime(p), *t, "{} was read", p.display());
        }
    }
    if !atime_works {
        eprintln!("note: this filesystem does not record atime; checked contents only");
    }
}
