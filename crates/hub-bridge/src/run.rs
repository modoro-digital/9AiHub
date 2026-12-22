//! Spawn one CLI run, stream its parsed events, and always clean up the process.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use hub_ir::StreamEvent;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::{classify_text, BridgeError, FailKind, Parser, Vendor};

/// Max stderr kept for error messages.
const STDERR_CAP: usize = 16 * 1024;
/// Time a CLI gets to exit on its own after its final event / stdout EOF.
const EXIT_GRACE: Duration = Duration::from_secs(3);

/// Everything needed to run the CLI once.
#[derive(Debug, Clone)]
pub struct Invocation {
    pub vendor: Vendor,
    /// Resolved executable.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Written to stdin, then stdin is closed.
    pub prompt: String,
    /// Requested model (shown until the CLI reports its own).
    pub model: String,
    /// Sign-in command for the error hint, e.g. `claude login`.
    pub login: String,
}

impl Invocation {
    pub fn new(vendor: Vendor, program: PathBuf, model: &str, prompt: String, login: &str) -> Self {
        Self {
            vendor,
            args: vendor.args(Some(model)),
            program,
            prompt,
            model: model.to_string(),
            login: login.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SpawnOptions {
    /// Overall limit for the run; the process group is killed when it passes.
    pub timeout: Duration,
}

/// A running CLI. Read events with [`Session::next`]. Dropping the session (e.g. the
/// client disconnected) kills the process group and reaps the child.
pub struct Session {
    rx: mpsc::Receiver<Result<StreamEvent, BridgeError>>,
    pid: Option<u32>,
}

impl Session {
    /// Next event; `None` once the run is over (after a `Stop` or an error).
    pub async fn next(&mut self) -> Option<Result<StreamEvent, BridgeError>> {
        self.rx.recv().await
    }

    /// OS process id of the CLI (for tests and diagnostics).
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }
}

fn with_hint(mut e: BridgeError, vendor: Vendor, login: &str) -> BridgeError {
    if e.kind == FailKind::Credential && !e.message.contains("in a terminal") {
        e.message = format!(
            "{}: {} (run `{login}` in a terminal)",
            vendor.cli_name(),
            e.message
        );
    }
    e
}

/// Kill the child's whole process group (Unix) and the child, then reap it.
async fn kill_and_reap(child: &mut Child, pgid: Option<u32>) {
    kill_group(pgid);
    let _ = child.start_kill();
    let _ = child.wait().await;
}

#[cfg(unix)]
fn kill_group(pgid: Option<u32>) {
    use nix::sys::signal::{killpg, Signal};
    use nix::unistd::Pid;
    if let Some(pid) = pgid.and_then(|p| i32::try_from(p).ok()).filter(|p| *p > 1) {
        // ESRCH (group already gone) is fine.
        let _ = killpg(Pid::from_raw(pid), Signal::SIGKILL);
    }
}

#[cfg(not(unix))]
fn kill_group(_pgid: Option<u32>) {
    // Windows: `kill_on_drop` + `start_kill` end the direct child (no Job object yet).
}

/// Start the CLI. `permit` (e.g. a semaphore permit) is held until the process is reaped.
pub async fn spawn<P: Send + 'static>(
    inv: Invocation,
    opts: SpawnOptions,
    permit: P,
) -> Result<Session, BridgeError> {
    let workdir = tempfile::Builder::new()
        .prefix("9aihub-bridge-")
        .tempdir()
        .map_err(|e| BridgeError::transient(format!("cannot create a temp directory: {e}")))?;
    let mut cmd = Command::new(&inv.program);
    cmd.args(&inv.args)
        .current_dir(workdir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd.spawn().map_err(|e| {
        let name = inv.program.display();
        if e.kind() == std::io::ErrorKind::NotFound {
            with_hint(
                BridgeError::new(
                    FailKind::Credential,
                    format!("`{name}` is not installed or not on PATH"),
                ),
                inv.vendor,
                &inv.login,
            )
        } else {
            BridgeError::transient(format!("cannot start `{name}`: {e}"))
        }
    })?;
    let pid = child.id();
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        kill_and_reap(&mut child, pid).await;
        return Err(BridgeError::transient("cannot open the CLI's pipes"));
    };

    let prompt = inv.prompt.clone();
    tokio::spawn(async move {
        // The CLI may exit early (e.g. not signed in); a broken pipe is not our error.
        let _ = stdin.write_all(prompt.as_bytes()).await;
        let _ = stdin.shutdown().await;
    });
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stderr.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if buf.len() < STDERR_CAP {
                        let take = n.min(STDERR_CAP - buf.len());
                        buf.extend_from_slice(&chunk[..take]);
                    }
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let (tx, rx) = mpsc::channel(64);
    let deadline = Instant::now() + opts.timeout;
    tokio::spawn(async move {
        let _permit = permit;
        let _workdir = workdir;
        let mut parser = Parser::new(inv.vendor, &inv.model);
        let mut lines = BufReader::new(stdout).lines();
        let send = |tx: &mpsc::Sender<_>, item| {
            let tx = tx.clone();
            async move {
                tokio::time::timeout_at(deadline, tx.send(item))
                    .await
                    .is_ok_and(|r| r.is_ok())
            }
        };
        // Why the loop ended early (we must kill): None = stdout EOF.
        let mut abort: Option<&'static str> = None;
        let mut done = false;
        loop {
            let line = tokio::select! {
                _ = tx.closed() => { abort = Some("client disconnected"); break; }
                _ = tokio::time::sleep_until(deadline) => {
                    let msg = format!(
                        "{} timed out after {}s",
                        inv.vendor.cli_name(),
                        opts.timeout.as_secs()
                    );
                    let _ = tx.try_send(Err(BridgeError::transient(msg)));
                    abort = Some("timeout");
                    break;
                }
                l = lines.next_line() => l,
            };
            match line {
                Ok(Some(l)) => {
                    for item in parser.feed_line(&l) {
                        let item = item.map_err(|e| with_hint(e, inv.vendor, &inv.login));
                        let is_err = item.is_err();
                        if !send(&tx, item).await {
                            abort = Some("client disconnected");
                            break;
                        }
                        if is_err {
                            abort = Some("failed");
                            break;
                        }
                    }
                    if abort.is_some() {
                        break;
                    }
                    if parser.saw_terminal() {
                        done = true;
                        break;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = send(
                        &tx,
                        Err(BridgeError::transient(format!(
                            "cannot read {} output: {e}",
                            inv.vendor.cli_name()
                        ))),
                    )
                    .await;
                    abort = Some("read error");
                    break;
                }
            }
        }

        if let Some(why) = abort {
            tracing::debug!(vendor = inv.vendor.as_str(), why, "bridge: killing CLI");
            kill_and_reap(&mut child, pid).await;
            stderr_task.abort();
            return;
        }

        // Final event seen or stdout closed: let the CLI exit by itself, then sweep the group.
        let status = tokio::time::timeout(EXIT_GRACE, child.wait()).await;
        kill_group(pid);
        let status = match status {
            Ok(Ok(s)) => Some(s),
            _ => {
                kill_and_reap(&mut child, pid).await;
                None
            }
        };
        let stderr_text = tokio::time::timeout(Duration::from_secs(1), stderr_task)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        if done {
            return;
        }
        // EOF without a final event: explain from stderr / the CLI's last error / exit code.
        let detail = [parser.last_error().unwrap_or(""), stderr_text.trim()]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" | ");
        let code = match status {
            Some(s) => match s.code() {
                Some(c) => format!("exited with code {c}"),
                None => "was killed by a signal".to_string(),
            },
            None => "did not exit".to_string(),
        };
        let kind = classify_text(&detail);
        let detail: String = detail.chars().take(500).collect();
        let msg = if detail.is_empty() {
            format!("{} {code} without a result", inv.vendor.cli_name())
        } else {
            format!("{} {code}: {detail}", inv.vendor.cli_name())
        };
        let _ = send(
            &tx,
            Err(with_hint(
                BridgeError::new(kind, msg),
                inv.vendor,
                &inv.login,
            )),
        )
        .await;
    });

    Ok(Session { rx, pid })
}
