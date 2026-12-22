//! Process lifecycle with fake CLI scripts (never the real CLIs): stdin prompt, empty temp
//! working directory, timeout kill, client-disconnect kill, no zombies, permit release.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hub_bridge::{spawn, FailKind, Invocation, Session, SpawnOptions, Vendor};
use hub_ir::StreamEvent;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Write an executable `sh` script.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn inv(vendor: Vendor, program: PathBuf, prompt: &str) -> Invocation {
    Invocation::new(
        vendor,
        program,
        "default",
        prompt.to_string(),
        "claude login",
    )
}

fn opts(secs: u64) -> SpawnOptions {
    SpawnOptions {
        timeout: Duration::from_secs(secs),
    }
}

async fn drain(s: &mut Session) -> (String, Option<hub_bridge::BridgeError>, bool) {
    let mut text = String::new();
    let mut stop = false;
    while let Some(item) = s.next().await {
        match item {
            Ok(StreamEvent::TextDelta { text: t, .. }) => text.push_str(&t),
            Ok(StreamEvent::Stop { .. }) => stop = true,
            Ok(_) => {}
            Err(e) => return (text, Some(e), stop),
        }
    }
    (text, None, stop)
}

/// `ps` state of `pid`: None = no such process, Some("Z…") = zombie.
fn ps_state(pid: u32) -> Option<String> {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .expect("ps");
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Wait until `pid` is gone (`allow_zombie`: a zombie reparented to init also counts).
async fn wait_gone(pid: u32, allow_zombie: bool) -> bool {
    for _ in 0..100 {
        match ps_state(pid) {
            None => return true,
            Some(s) if allow_zombie && s.starts_with('Z') => return true,
            _ => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    false
}

async fn read_pid(path: &Path) -> u32 {
    for _ in 0..100 {
        if let Ok(s) = std::fs::read_to_string(path) {
            if let Ok(p) = s.trim().parse() {
                return p;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no pid file at {}", path.display());
}

#[tokio::test]
async fn success_prompt_on_stdin_in_empty_temp_dir() {
    let dir = tempfile::tempdir().unwrap();
    let rec = dir.path().join("rec");
    std::fs::create_dir(&rec).unwrap();
    let fixture = fixtures().join("claude/success.jsonl");
    let bin = script(
        dir.path(),
        "claude",
        &format!(
            "cat > '{r}/stdin'\npwd > '{r}/cwd'\nls -A | wc -l > '{r}/entries'\necho \"$@\" > '{r}/args'\ncat '{f}'",
            r = rec.display(),
            f = fixture.display()
        ),
    );
    let mut s = spawn(inv(Vendor::Claude, bin, "What is 2+2?"), opts(20), ())
        .await
        .expect("spawn");
    let (text, err, stop) = drain(&mut s).await;
    assert!(err.is_none(), "{err:?}");
    assert!(stop);
    assert_eq!(text, "Hello from Claude");
    assert_eq!(
        std::fs::read_to_string(rec.join("stdin")).unwrap(),
        "What is 2+2?"
    );
    let args = std::fs::read_to_string(rec.join("args")).unwrap();
    assert!(
        args.starts_with("-p --output-format stream-json --verbose"),
        "{args}"
    );
    assert!(
        !args.contains("2+2"),
        "prompt never goes on the command line"
    );
    assert_eq!(
        std::fs::read_to_string(rec.join("entries")).unwrap().trim(),
        "0"
    );
    let cwd = std::fs::read_to_string(rec.join("cwd")).unwrap();
    assert!(cwd.contains("9aihub-bridge-"), "{cwd}");
    // The temp working directory is removed after the run.
    let cwd = PathBuf::from(cwd.trim());
    for _ in 0..50 {
        if !cwd.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!cwd.exists(), "temp dir cleaned up");
    let pid = s.pid().expect("pid");
    assert!(wait_gone(pid, false).await, "child reaped (no zombie)");
}

#[tokio::test]
async fn auth_failure_on_stderr_maps_to_credential_with_login_hint() {
    let dir = tempfile::tempdir().unwrap();
    let stderr = fixtures().join("gemini/auth_stderr.txt");
    let bin = script(
        dir.path(),
        "gemini",
        &format!("cat > /dev/null\ncat '{}' >&2\nexit 41", stderr.display()),
    );
    let mut i = inv(Vendor::Gemini, bin, "hi");
    i.login = "gemini".into();
    let mut s = spawn(i, opts(20), ()).await.expect("spawn");
    let (_, err, _) = drain(&mut s).await;
    let err = err.expect("error");
    assert_eq!(err.kind, FailKind::Credential);
    assert!(
        err.message.contains("exited with code 41"),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("run `gemini` in a terminal"),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn usage_limit_maps_to_rate_limit() {
    let dir = tempfile::tempdir().unwrap();
    let f = fixtures().join("codex/usage_limit.jsonl");
    let bin = script(
        dir.path(),
        "codex",
        &format!("cat > /dev/null\ncat '{}'", f.display()),
    );
    let mut s = spawn(inv(Vendor::Codex, bin, "hi"), opts(20), ())
        .await
        .expect("spawn");
    let (_, err, _) = drain(&mut s).await;
    assert_eq!(err.map(|e| e.kind), Some(FailKind::RateLimit));
}

#[tokio::test]
async fn missing_binary_is_a_credential_error() {
    let r = spawn(
        inv(
            Vendor::Claude,
            PathBuf::from("/definitely/not/here/claude"),
            "hi",
        ),
        opts(5),
        (),
    )
    .await;
    let e = r.err().expect("error");
    assert_eq!(e.kind, FailKind::Credential);
    assert!(e.message.contains("claude login"), "{}", e.message);
}

/// A CLI that prints its pid, starts a grandchild, emits the first text delta, then hangs.
fn hanging_cli(dir: &Path) -> PathBuf {
    let d = dir.display();
    script(
        dir,
        "claude",
        &format!(
            "echo $$ > '{d}/pid'\nsleep 60 &\necho $! > '{d}/grandchild'\n\
             echo '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"h\",\"model\":\"m\"}}'\n\
             echo '{{\"type\":\"stream_event\",\"event\":{{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"partial\"}}}}}}'\n\
             sleep 60\n"
        ),
    )
}

#[tokio::test]
async fn timeout_kills_the_process_group() {
    let dir = tempfile::tempdir().unwrap();
    let bin = hanging_cli(dir.path());
    let started = std::time::Instant::now();
    let mut s = spawn(inv(Vendor::Claude, bin, "hi"), opts(1), ())
        .await
        .expect("spawn");
    let (text, err, stop) = drain(&mut s).await;
    assert_eq!(text, "partial");
    assert!(!stop);
    let err = err.expect("timeout error");
    assert_eq!(err.kind, FailKind::Transient);
    assert!(
        err.message.contains("timed out after 1s"),
        "{}",
        err.message
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    let pid = read_pid(&dir.path().join("pid")).await;
    let grandchild = read_pid(&dir.path().join("grandchild")).await;
    assert!(wait_gone(pid, false).await, "CLI killed and reaped");
    assert!(
        wait_gone(grandchild, true).await,
        "grandchild killed with the group"
    );
}

#[tokio::test]
async fn client_disconnect_kills_the_process_and_releases_the_permit() {
    let dir = tempfile::tempdir().unwrap();
    let bin = hanging_cli(dir.path());
    let sem = Arc::new(tokio::sync::Semaphore::new(1));
    let permit = sem.clone().try_acquire_owned().unwrap();
    let mut s = spawn(inv(Vendor::Claude, bin, "hi"), opts(120), permit)
        .await
        .expect("spawn");
    // Read until the first text delta, then the client goes away.
    loop {
        match s.next().await {
            Some(Ok(StreamEvent::TextDelta { .. })) => break,
            Some(Ok(_)) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(sem.available_permits(), 0, "permit held while the CLI runs");
    let pid = s.pid().expect("pid");
    drop(s);
    let grandchild = read_pid(&dir.path().join("grandchild")).await;
    assert!(
        wait_gone(pid, false).await,
        "CLI killed and reaped (no zombie)"
    );
    assert!(wait_gone(grandchild, true).await, "grandchild killed");
    for _ in 0..100 {
        if sem.available_permits() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(sem.available_permits(), 1, "permit released after reaping");
}

#[tokio::test]
async fn stray_helpers_are_swept_after_a_normal_exit() {
    let dir = tempfile::tempdir().unwrap();
    let f = fixtures().join("claude/success.jsonl");
    let d = dir.path().display();
    let bin = script(
        dir.path(),
        "claude",
        &format!(
            "cat > /dev/null\nsleep 60 &\necho $! > '{d}/grandchild'\ncat '{}'",
            f.display()
        ),
    );
    let mut s = spawn(inv(Vendor::Claude, bin, "hi"), opts(20), ())
        .await
        .expect("spawn");
    let (_, err, stop) = drain(&mut s).await;
    assert!(err.is_none() && stop);
    let grandchild = read_pid(&dir.path().join("grandchild")).await;
    assert!(
        wait_gone(grandchild, true).await,
        "helper left behind by the CLI is killed"
    );
}
