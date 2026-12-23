//! The built-in harness `9aihub-mini/1` (ADR-016 §5). The loop runs in this
//! process and talks to the hub over loopback (`/v1/chat/completions`, a
//! temporary hub key); the model's tools act on the throwaway workspace, and
//! `run_command` executes in the sandbox with no network.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::grade::tail;
use crate::plan::PinnedModel;
use crate::sandbox::{Limits, RunSpec, Sandbox, Workspace};

/// Largest file the model may read or write in one call.
pub const FILE_LIMIT: usize = 256 * 1024;
/// Command output returned to the model (tail).
pub const TOOL_OUTPUT_LIMIT: usize = 24 * 1024;

#[derive(Debug, Clone)]
pub struct AgentConfig {
    /// `http://127.0.0.1:<port>`
    pub hub_url: String,
    /// Temporary hub key for this run.
    pub key: String,
    pub model: PinnedModel,
    pub max_turns: u32,
    pub attempt_timeout: Duration,
    /// Per-attempt USD cap (priced from response usage).
    pub attempt_usd: Option<f64>,
    pub command_limits: Limits,
    pub max_tokens: u32,
    /// Shown to the model (the command only, never test names).
    pub test_cmd: Option<String>,
}

/// Why an attempt ended.
#[derive(Debug, Clone, PartialEq)]
pub enum EndReason {
    Finished,
    /// The model answered without a tool call.
    NoToolCalls,
    TurnCap,
    Timeout,
    OverBudget(String),
    /// 429 (not the key), 5xx, connection errors: retried once, then excluded.
    Infra(String),
    /// Other 4xx (context overflow, guard block, bad request): graded as is.
    RequestError(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentResult {
    pub end: EndReason,
    pub turns: u32,
    /// HTTP calls that reached the hub.
    pub requests: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    /// Priced from response usage (the ledger is authoritative).
    pub est_cost_usd: f64,
}

fn system_prompt(test_cmd: Option<&str>) -> String {
    let mut s = String::from(
        "You are a coding agent. The repository is the current directory. Complete the user's \
         task by editing files with the tools. Paths are relative to the repository root. \
         write_file replaces the whole file. run_command runs a shell command in the repository \
         root without network access. Do not ask questions; when the change is complete, call \
         finish.",
    );
    if let Some(t) = test_cmd {
        s.push_str(&format!(" The project's test command is `{t}`."));
    }
    s
}

fn tools() -> Value {
    json!([
        {"type": "function", "function": {
            "name": "list_files",
            "description": "List files and directories (directories end with /).",
            "parameters": {"type": "object", "properties": {
                "path": {"type": "string", "description": "Directory, default ."},
                "recursive": {"type": "boolean"}
            }}
        }},
        {"type": "function", "function": {
            "name": "read_file",
            "description": "Read a UTF-8 text file.",
            "parameters": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}
        }},
        {"type": "function", "function": {
            "name": "write_file",
            "description": "Create or replace a file with the given content.",
            "parameters": {"type": "object", "properties": {
                "path": {"type": "string"}, "content": {"type": "string"}
            }, "required": ["path", "content"]}
        }},
        {"type": "function", "function": {
            "name": "run_command",
            "description": "Run a shell command in the repository root (no network). Returns exit code and output.",
            "parameters": {"type": "object", "properties": {"command": {"type": "string"}}, "required": ["command"]}
        }},
        {"type": "function", "function": {
            "name": "finish",
            "description": "Call when the task is complete.",
            "parameters": {"type": "object", "properties": {"summary": {"type": "string"}}}
        }}
    ])
}

/// Resolve a model-supplied path inside `root`. Refuses absolute paths, `..`,
/// `.git`, and anything whose real location (symlinks followed) is outside.
pub fn confine(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim();
    let rel = rel.strip_prefix("./").unwrap_or(rel);
    if rel.is_empty() || rel == "." {
        return Ok(root.to_path_buf());
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err("absolute paths are not allowed".into());
    }
    for c in p.components() {
        match c {
            Component::Normal(s) if s == ".git" => return Err(".git is not accessible".into()),
            Component::Normal(_) | Component::CurDir => {}
            _ => return Err("path must stay inside the repository".into()),
        }
    }
    let root_real = root.canonicalize().map_err(|e| format!("workspace: {e}"))?;
    let full = root.join(p);
    // Deepest existing ancestor (or the path itself) must resolve inside the root.
    let mut probe = full.clone();
    loop {
        if probe.symlink_metadata().is_ok() {
            let real = probe.canonicalize().map_err(|e| e.to_string())?;
            if !real.starts_with(&root_real) {
                return Err("path resolves outside the repository".into());
            }
            break;
        }
        if !probe.pop() {
            break;
        }
    }
    Ok(full)
}

fn list(root: &Path, dir: &Path, recursive: bool, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = rd.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for e in items {
        if out.len() >= 1_000 {
            return;
        }
        let name = e.file_name();
        if name == ".git" {
            continue;
        }
        let path = e.path();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            // Models see repo paths with `/` on every OS (Windows yields `\\`).
            .replace('\\', "/");
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            out.push(format!("{rel}/"));
            if recursive && name != "node_modules" && name != "target" {
                list(root, &path, true, out);
            }
        } else {
            out.push(rel);
        }
    }
}

/// Run one tool call. Returns the text given back to the model, and whether it was `finish`.
pub fn run_tool(
    name: &str,
    args: &Value,
    ws: &Workspace,
    sandbox: &dyn Sandbox,
    cache: &Path,
    limits: Limits,
) -> (String, bool) {
    let root = ws.src();
    let path = args["path"].as_str().unwrap_or(".");
    match name {
        "finish" => ("ok".into(), true),
        "list_files" => match confine(&root, path) {
            Ok(dir) => {
                let mut out = Vec::new();
                list(
                    &root,
                    &dir,
                    args["recursive"].as_bool().unwrap_or(false),
                    &mut out,
                );
                if out.len() >= 1_000 {
                    out.push("… (truncated)".into());
                }
                (out.join("\n"), false)
            }
            Err(e) => (format!("error: {e}"), false),
        },
        "read_file" => match confine(&root, path) {
            Ok(p) => match std::fs::metadata(&p) {
                Ok(m) if m.len() as usize > FILE_LIMIT => (
                    format!("error: file is {} bytes (limit {FILE_LIMIT})", m.len()),
                    false,
                ),
                Ok(_) => match std::fs::read(&p) {
                    Ok(b) => (String::from_utf8_lossy(&b).into_owned(), false),
                    Err(e) => (format!("error: {e}"), false),
                },
                Err(e) => (format!("error: {e}"), false),
            },
            Err(e) => (format!("error: {e}"), false),
        },
        "write_file" => {
            let content = args["content"].as_str().unwrap_or("");
            if content.len() > FILE_LIMIT {
                return (format!("error: content over {FILE_LIMIT} bytes"), false);
            }
            match confine(&root, path) {
                Ok(p) if p == root => ("error: path is a directory".into(), false),
                Ok(p) => {
                    let r = p
                        .parent()
                        .map(std::fs::create_dir_all)
                        .unwrap_or(Ok(()))
                        .and_then(|_| {
                            // Re-check after creating parents (a racing symlink cannot appear:
                            // nothing else runs in the workspace while a tool runs).
                            std::fs::write(&p, content)
                        });
                    match r {
                        Ok(()) => (format!("wrote {} bytes to {path}", content.len()), false),
                        Err(e) => (format!("error: {e}"), false),
                    }
                }
                Err(e) => (format!("error: {e}"), false),
            }
        }
        "run_command" => {
            let cmd = args["command"].as_str().unwrap_or("");
            if cmd.trim().is_empty() {
                return ("error: empty command".into(), false);
            }
            match sandbox.run(&RunSpec {
                ws,
                cmd,
                network: false,
                cache,
                limits,
            }) {
                Ok(out) => {
                    let head = if out.timed_out {
                        format!("timed out after {}s", out.duration.as_secs())
                    } else {
                        format!("exit code {}", out.exit_code.unwrap_or(-1))
                    };
                    (
                        format!("{head}\n{}", tail(&out.output, TOOL_OUTPUT_LIMIT)),
                        false,
                    )
                }
                Err(e) => (format!("error: {e}"), false),
            }
        }
        other => (format!("error: unknown tool {other}"), false),
    }
}

fn classify_http(status: u16, body: &str) -> EndReason {
    let msg: String = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v["error"]["message"]
                .as_str()
                .or_else(|| v["message"].as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(300).collect());
    let text = format!("HTTP {status}: {msg}");
    match status {
        429 if msg.contains("9AIHub key") => EndReason::OverBudget(text),
        429 if msg.contains("Runaway Guard") => EndReason::RequestError(text),
        429 | 500..=599 | 403 | 401 => EndReason::Infra(text),
        _ => EndReason::RequestError(text),
    }
}

/// Run one attempt.
pub async fn run(
    cfg: &AgentConfig,
    http: &reqwest::Client,
    prompt: &str,
    ws: Arc<Workspace>,
    sandbox: Arc<dyn Sandbox>,
    cache: PathBuf,
) -> AgentResult {
    let start = Instant::now();
    let mut res = AgentResult {
        end: EndReason::TurnCap,
        turns: 0,
        requests: 0,
        input_tokens: 0,
        output_tokens: 0,
        cache_read_tokens: 0,
        est_cost_usd: 0.0,
    };
    let mut messages = vec![
        json!({"role": "system", "content": system_prompt(cfg.test_cmd.as_deref())}),
        json!({"role": "user", "content": prompt}),
    ];
    let url = format!("{}/v1/chat/completions", cfg.hub_url.trim_end_matches('/'));
    while res.turns < cfg.max_turns {
        let remaining = cfg.attempt_timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            res.end = EndReason::Timeout;
            return res;
        }
        res.turns += 1;
        let body = json!({
            "model": cfg.model.id,
            "messages": messages,
            "tools": tools(),
            "tool_choice": "auto",
            "max_tokens": cfg.max_tokens,
            "temperature": 0,
            "stream": false,
        });
        let sent = http
            .post(&url)
            .bearer_auth(&cfg.key)
            .header("user-agent", crate::HARNESS)
            .timeout(remaining.min(Duration::from_secs(300)))
            .json(&body)
            .send()
            .await;
        let resp = match sent {
            Ok(r) => r,
            Err(e) if e.is_timeout() && start.elapsed() >= cfg.attempt_timeout => {
                res.end = EndReason::Timeout;
                return res;
            }
            Err(e) => {
                res.end = EndReason::Infra(format!("hub request failed: {e}"));
                return res;
            }
        };
        res.requests += 1;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status >= 400 {
            res.end = classify_http(status, &text);
            return res;
        }
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            res.end = EndReason::Infra("hub returned invalid JSON".into());
            return res;
        };
        let u = &v["usage"];
        let prompt_tokens = u["prompt_tokens"].as_u64().unwrap_or(0);
        let cached = u["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .unwrap_or(0);
        let completion = u["completion_tokens"].as_u64().unwrap_or(0);
        res.input_tokens += prompt_tokens;
        res.cache_read_tokens += cached;
        res.output_tokens += completion;
        let m = &cfg.model;
        res.est_cost_usd += ((prompt_tokens.saturating_sub(cached)) as f64 * m.input_per_mtok
            + cached as f64 * m.cache_read_per_mtok.unwrap_or(m.input_per_mtok)
            + completion as f64 * m.output_per_mtok)
            / 1e6;
        let msg = v["choices"][0]["message"].clone();
        let calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
        let mut assistant = json!({"role": "assistant", "content": msg["content"].clone()});
        if !calls.is_empty() {
            assistant["tool_calls"] = Value::Array(calls.clone());
        }
        messages.push(assistant);
        if let Some(cap) = cfg.attempt_usd {
            if res.est_cost_usd > cap {
                res.end = EndReason::OverBudget(format!(
                    "attempt cap ${cap:.2} reached (${:.4})",
                    res.est_cost_usd
                ));
                return res;
            }
        }
        if calls.is_empty() {
            res.end = EndReason::NoToolCalls;
            return res;
        }
        let mut finished = false;
        for call in calls {
            let id = call["id"].as_str().unwrap_or("").to_string();
            let name = call["function"]["name"].as_str().unwrap_or("").to_string();
            let raw = call["function"]["arguments"].as_str().unwrap_or("{}");
            let (out, fin) = match serde_json::from_str::<Value>(raw) {
                Ok(args) => {
                    let ws = Arc::clone(&ws);
                    let sandbox = Arc::clone(&sandbox);
                    let cache = cache.clone();
                    let mut limits = cfg.command_limits;
                    let left = cfg.attempt_timeout.saturating_sub(start.elapsed());
                    limits.timeout = limits.timeout.min(left.max(Duration::from_secs(1)));
                    tokio::task::spawn_blocking(move || {
                        run_tool(&name, &args, &ws, sandbox.as_ref(), &cache, limits)
                    })
                    .await
                    .unwrap_or_else(|e| (format!("error: tool crashed: {e}"), false))
                }
                Err(_) => ("error: arguments are not valid JSON".into(), false),
            };
            finished |= fin;
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": out}));
        }
        if finished {
            res.end = EndReason::Finished;
            return res;
        }
        if start.elapsed() >= cfg.attempt_timeout {
            res.end = EndReason::Timeout;
            return res;
        }
    }
    res.end = EndReason::TurnCap;
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::LocalSandbox;

    #[test]
    fn file_tools_are_confined() {
        let base = tempfile::tempdir().unwrap();
        let ws = Workspace::create(base.path()).unwrap();
        let root = ws.src();
        std::fs::write(root.join("a.txt"), "hi").unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let outside = base.path().join("secret.txt");
        std::fs::write(&outside, "TOP SECRET").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("link.txt")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.path(), root.join("updir")).unwrap();

        assert!(confine(&root, "a.txt").is_ok());
        assert!(confine(&root, "new/dir/b.txt").is_ok());
        for bad in ["/etc/passwd", "../secret.txt", "a/../../x", ".git/config"] {
            assert!(confine(&root, bad).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            assert!(confine(&root, "link.txt").is_err());
            assert!(confine(&root, "updir/secret.txt").is_err());
            assert!(confine(&root, "updir/new.txt").is_err());
        }
        let cache = base.path().join("cache");
        let l = Limits::default();
        let (out, _) = run_tool(
            "read_file",
            &json!({"path": "link.txt"}),
            &ws,
            &LocalSandbox,
            &cache,
            l,
        );
        assert!(out.starts_with("error"), "{out}");
        assert!(!out.contains("TOP SECRET"));
        let (out, _) = run_tool(
            "write_file",
            &json!({"path": "src/new.rs", "content": "fn x() {}"}),
            &ws,
            &LocalSandbox,
            &cache,
            l,
        );
        assert!(out.starts_with("wrote"), "{out}");
        assert_eq!(
            std::fs::read_to_string(root.join("src/new.rs")).unwrap(),
            "fn x() {}"
        );
        let (out, _) = run_tool(
            "list_files",
            &json!({"recursive": true}),
            &ws,
            &LocalSandbox,
            &cache,
            l,
        );
        assert!(
            out.contains("a.txt") && out.contains("src/new.rs") && !out.contains(".git"),
            "{out}"
        );
        let (_, fin) = run_tool("finish", &json!({}), &ws, &LocalSandbox, &cache, l);
        assert!(fin);
    }

    #[test]
    fn http_errors_are_classified() {
        let key = r#"{"error":{"message":"daily USD limit of $1.00 reached for 9AIHub key 'prove-x' (used $1.01)"}}"#;
        assert!(matches!(classify_http(429, key), EndReason::OverBudget(_)));
        assert!(matches!(classify_http(429, "{}"), EndReason::Infra(_)));
        assert!(matches!(classify_http(503, "x"), EndReason::Infra(_)));
        assert!(matches!(
            classify_http(400, "context too long"),
            EndReason::RequestError(_)
        ));
    }
}
