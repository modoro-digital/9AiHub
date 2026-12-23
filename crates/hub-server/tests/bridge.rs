//! CLI Bridge end to end (ADR-009) with fake CLI scripts; the real CLIs are never run.
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use hub_server::{start, ServerOptions};
use hub_store::Paths;
use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hub-bridge/tests/fixtures")
        .join(path)
}

/// An executable `sh` script that records it ran (`<dir>/ran`), then runs `body`.
fn fake_cli(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(
        &p,
        format!(
            "#!/bin/sh\n[ \"$1\" = --version ] && {{ echo '9.9.9 (fake)'; exit 0; }}\necho $$ >> '{d}/ran'\n{body}\n",
            d = dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// A CLI that swallows stdin and prints a fixture.
fn fixture_cli(dir: &Path, name: &str, fixture_path: &str) -> PathBuf {
    fake_cli(
        dir,
        name,
        &format!("cat > /dev/null\ncat '{}'", fixture(fixture_path).display()),
    )
}

fn ran(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("ran"))
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

/// Start a hub whose config.toml has `extra` appended (e.g. `[bridges.claude-cli]`).
async fn hub_with(extra: &str) -> Hub {
    std::env::set_var("NINEAIHUB_SECRETS", "file");
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("config.toml"), extra).unwrap();
    let handle = start(ServerOptions {
        paths: Paths::under(dir.path()),
        host: Some("127.0.0.1".into()),
        port: Some(0),
    })
    .await
    .expect("start");
    Hub {
        base: handle.base_url(),
        key: handle.api_key.clone(),
        admin: handle.admin_token.clone(),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        handle,
        dir,
    }
}

/// Router health of bridge `id` from `/api/bridges` (null until it has run).
async fn bridge_health(hub: &Hub, id: &str) -> Value {
    let list: Vec<Value> = hub.get("/api/bridges").await.json().await.unwrap();
    list.into_iter()
        .find(|b| b["id"] == id)
        .map(|b| b["health"].clone())
        .expect("bridge")
}

fn bridge_cfg(id: &str, cli: &Path, more: &str) -> String {
    format!(
        "[bridges.{id}]\nenabled = true\ncommand = \"{}\"\n{more}\n",
        cli.display()
    )
}

/// Profile: the bridge first, then an Anthropic account on `mock`.
async fn bridge_then_api(hub: &Hub, bridge: &str, mock: &MockServer) {
    hub.add_account("anthropic", "api", mock).await;
    let r = hub
        .set_profiles(json!({
            "default_profile": "t",
            "profiles": [{"id": "t", "tiers": [
                {"name": "subscription", "targets": [format!("{bridge}/default")]},
                {"name": "api", "targets": ["anthropic/claude-haiku-5-5"]}
            ]}]
        }))
        .await;
    assert_eq!(r.status(), 200);
}

async fn api_mock(text: &str) -> MockServer {
    let m = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message(text)))
        .mount(&m)
        .await;
    m
}

fn msg(stream: bool) -> Value {
    json!({"model": "hub/t", "max_tokens": 64, "stream": stream,
           "messages": [{"role": "user", "content": "hi"}]})
}

fn text_of(v: &Value) -> String {
    v["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn bridges_are_disabled_by_default_and_hidden_from_providers() {
    let bin = tempfile::tempdir().unwrap();
    let cli = fixture_cli(bin.path(), "claude", "claude/success.jsonl");
    // A command override alone does not enable anything.
    let hub = hub_with(&format!(
        "[bridges.claude-cli]\ncommand = \"{}\"\n",
        cli.display()
    ))
    .await;
    let list: Vec<Value> = hub.get("/api/bridges").await.json().await.unwrap();
    let ids: Vec<&str> = list.iter().map(|b| b["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec!["claude-cli", "codex-cli", "gemini-cli"]);
    assert!(list.iter().all(|b| b["enabled"] == false));
    assert_eq!(
        list[0]["detected"]["found"],
        Value::Null,
        "Detection has no `found` field"
    );
    assert!(
        list[0]["detected"]["path"].as_str().is_some(),
        "override is detected"
    );
    assert_eq!(list[0]["detected"]["version"], "9.9.9 (fake)");
    assert_eq!(list[0]["command_override"], true);
    assert!(list[0]["terms_url"]
        .as_str()
        .unwrap()
        .starts_with("https://"));
    let provs: Vec<Value> = hub.get("/api/providers").await.json().await.unwrap();
    assert!(provs
        .iter()
        .all(|p| !p["id"].as_str().unwrap().ends_with("-cli")));
    let models: Value = hub.get_proxy("/v1/models").await.json().await.unwrap();
    assert!(!models.to_string().contains("claude-cli/"));
    for model in ["claude-cli/default", "hub/subscription"] {
        let r = hub
            .anthropic(json!({"model": model, "max_tokens": 8,
                              "messages": [{"role": "user", "content": "hi"}]}))
            .await;
        assert_eq!(r.status(), 503, "{model}");
    }
    let r = hub
        .post("/api/providers/claude-cli/accounts", json!({"label": "x"}))
        .await;
    assert_eq!(r.status(), 400, "bridges are not key providers");
    assert_eq!(ran(bin.path()), 0, "the CLI never ran");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn enable_via_api_then_serve_stream_and_json_at_zero_cost() {
    let bin = tempfile::tempdir().unwrap();
    let cli = fixture_cli(bin.path(), "claude", "claude/success.jsonl");
    let hub = hub_with(&format!(
        "[bridges.claude-cli]\ncommand = \"{}\"\n",
        cli.display()
    ))
    .await;
    // `command` cannot be changed over the API (ignored); everything else can.
    let r = hub
        .send_json(
            reqwest::Method::PATCH,
            "/api/bridges/claude-cli",
            json!({"enabled": true, "max_concurrency": 3, "command": "/bin/evil"}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["enabled"], true);
    assert_eq!(v["max_concurrency"], 3);
    let cfg = std::fs::read_to_string(hub.dir.path().join("config.toml")).unwrap();
    assert!(!cfg.contains("/bin/evil"));
    let bad = hub
        .send_json(
            reqwest::Method::PATCH,
            "/api/bridges/claude-cli",
            json!({"max_concurrency": 0}),
        )
        .await;
    assert_eq!(bad.status(), 400);
    let models: Value = hub.get_proxy("/v1/models").await.json().await.unwrap();
    assert!(models.to_string().contains("claude-cli/default"));

    // Non-streaming.
    let r = hub
        .anthropic(json!({"model": "claude-cli/default", "max_tokens": 8,
                          "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-route"], "claude-cli/default");
    let v: Value = r.json().await.unwrap();
    assert_eq!(text_of(&v), "Hello from Claude");
    assert_eq!(v["usage"]["output_tokens"], 5);

    // Streaming, OpenAI format.
    let r = hub
        .openai(json!({"model": "claude-cli/sonnet", "stream": true,
                       "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    assert!(body.contains("Hello"), "{body}");
    assert!(body.contains(" from Claude"), "{body}");
    assert!(body.trim_end().ends_with("data: [DONE]"), "{body}");

    let logs = hub.logs(2).await;
    for l in &logs {
        assert_eq!(l["billing"], "subscription", "{l}");
        assert_eq!(l["cost_usd"], 0.0);
        assert_eq!(l["status"], 200);
        assert_eq!(l["provider"], "claude-cli");
    }
    assert_eq!(ran(bin.path()), 2);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn auth_error_is_credential_with_login_hint_and_falls_back() {
    let bin = tempfile::tempdir().unwrap();
    let cli = fixture_cli(bin.path(), "claude", "claude/not_logged_in.jsonl");
    let hub = hub_with(&bridge_cfg("claude-cli", &cli, "")).await;
    let mock = api_mock("from api").await;
    bridge_then_api(&hub, "claude-cli", &mock).await;
    let r = hub.anthropic(msg(false)).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-attempts"], "2");
    assert_eq!(text_of(&r.json().await.unwrap()), "from api");
    let logs = hub.logs(1).await;
    let reason = logs[0]["route_reason"].as_str().unwrap();
    assert!(
        reason.contains("credential (Claude Code: Not logged in"),
        "{reason}"
    );
    assert!(
        reason.contains("run `claude login` in a terminal"),
        "{reason}"
    );
    assert!(logs[0]["billing"].is_null());
    // The whole bridge account cools down: the next request does not spawn the CLI.
    let h = bridge_health(&hub, "claude-cli").await;
    assert_eq!(h["state"], "cooldown", "{h}");
    let r = hub.anthropic(msg(false)).await;
    assert_eq!(r.status(), 200);
    assert_eq!(ran(bin.path()), 1);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn usage_limit_is_rate_limit_and_falls_back_to_next_tier() {
    let bin = tempfile::tempdir().unwrap();
    let cli = fixture_cli(bin.path(), "codex", "codex/usage_limit.jsonl");
    let hub = hub_with(&bridge_cfg("codex-cli", &cli, "")).await;
    let mock = api_mock("from api").await;
    bridge_then_api(&hub, "codex-cli", &mock).await;
    let r = hub.anthropic(msg(true)).await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    assert!(body.contains("from api"), "{body}");
    let logs = hub.logs(1).await;
    let reason = logs[0]["route_reason"].as_str().unwrap();
    assert!(reason.contains("rate limited"), "{reason}");
    assert!(reason.contains("usage limit"), "{reason}");
    let h = bridge_health(&hub, "codex-cli").await;
    assert_eq!(h["state"], "cooldown");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn requests_with_tools_skip_the_bridge_unless_policy_is_ignore() {
    let bin = tempfile::tempdir().unwrap();
    let cli = fixture_cli(bin.path(), "gemini", "gemini/success.jsonl");
    let hub = hub_with(&bridge_cfg("gemini-cli", &cli, "")).await;
    let mock = api_mock("from api").await;
    bridge_then_api(&hub, "gemini-cli", &mock).await;
    let mut body = msg(false);
    body["tools"] =
        json!([{"name": "ls", "description": "list", "input_schema": {"type": "object"}}]);
    let r = hub.anthropic(body.clone()).await;
    assert_eq!(r.status(), 200);
    assert_eq!(text_of(&r.json().await.unwrap()), "from api");
    let logs = hub.logs(1).await;
    let reason = logs[0]["route_reason"].as_str().unwrap();
    assert!(
        reason.contains("skipped: request has client tools"),
        "{reason}"
    );
    assert_eq!(ran(bin.path()), 0, "the CLI was not spawned");
    // The skip does not cool the bridge down.
    assert_eq!(bridge_health(&hub, "gemini-cli").await["state"], "ok");

    let r = hub
        .send_json(
            reqwest::Method::PATCH,
            "/api/bridges/gemini-cli",
            json!({"tools": "ignore"}),
        )
        .await;
    assert_eq!(r.status(), 200);
    // A new conversation (the first one is pinned to the API account, ADR-014).
    body["messages"][0]["content"] = json!("hello again");
    let r = hub.anthropic(body).await;
    assert_eq!(r.status(), 200);
    assert_eq!(text_of(&r.json().await.unwrap()), "Hello from Gemini");
    assert_eq!(ran(bin.path()), 1);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn concurrency_cap_falls_through_when_busy() {
    let bin = tempfile::tempdir().unwrap();
    let f = fixture("claude/success.jsonl");
    let cli = fake_cli(
        bin.path(),
        "claude",
        &format!("cat > /dev/null\nsleep 1\ncat '{}'", f.display()),
    );
    let hub = hub_with(&bridge_cfg("claude-cli", &cli, "max_concurrency = 1")).await;
    let mock = api_mock("from api").await;
    bridge_then_api(&hub, "claude-cli", &mock).await;
    let (a, b, c) = tokio::join!(
        hub.anthropic(msg(false)),
        hub.anthropic(msg(false)),
        hub.anthropic(msg(false))
    );
    let mut texts = Vec::new();
    for r in [a, b, c] {
        assert_eq!(r.status(), 200);
        texts.push(text_of(&r.json().await.unwrap()));
    }
    texts.sort();
    assert_eq!(texts, vec!["Hello from Claude", "from api", "from api"]);
    assert_eq!(ran(bin.path()), 1, "only one CLI ran at a time");
    let logs = hub.logs(3).await;
    assert!(logs
        .iter()
        .any(|l| l["route_reason"].as_str().unwrap().contains("busy: 1")));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn bridges_are_local_only() {
    let bin = tempfile::tempdir().unwrap();
    let cli = fixture_cli(bin.path(), "claude", "claude/success.jsonl");
    // Accept the owner's key on proxied requests too, so the router (not auth) decides.
    let cfg = format!(
        "{}\n[public]\nallow_owner_key = true\n",
        bridge_cfg("claude-cli", &cli, "")
    );
    let hub = hub_with(&cfg).await;
    let mock = api_mock("from api").await;
    bridge_then_api(&hub, "claude-cli", &mock).await;
    // Same peer, but through a reverse proxy / tunnel.
    let r = hub
        .http
        .post(hub.url("/v1/messages"))
        .header("x-api-key", &hub.key)
        .header("x-forwarded-for", "203.0.113.9")
        .json(&msg(false))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(text_of(&r.json().await.unwrap()), "from api");
    let logs = hub.logs(1).await;
    assert!(logs[0]["route_reason"]
        .as_str()
        .unwrap()
        .contains("subscription bridges are local-only"));
    // Same peer, no proxy headers, but a hub-issued key: never a subscription.
    let r = hub.post("/api/keys", json!({"name": "friend"})).await;
    assert_eq!(r.status(), 201);
    let token = r.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let r = hub
        .http
        .post(hub.url("/v1/messages"))
        .header("x-api-key", &token)
        .json(&msg(false))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(text_of(&r.json().await.unwrap()), "from api");
    let logs = hub.logs(1).await;
    assert!(logs[0]["route_reason"]
        .as_str()
        .unwrap()
        .contains("subscription bridges are local-only"));
    assert_eq!(ran(bin.path()), 0);
    hub.handle.shutdown().await;
}

fn ps_state(pid: u32) -> Option<String> {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[tokio::test]
async fn client_disconnect_kills_the_cli() {
    let bin = tempfile::tempdir().unwrap();
    let d = bin.path().display();
    let cli = fake_cli(
        bin.path(),
        "claude",
        &format!(
            "cat > /dev/null\necho $$ > '{d}/pid'\n\
             echo '{{\"type\":\"stream_event\",\"event\":{{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"first\"}}}}}}'\n\
             sleep 60"
        ),
    );
    let hub = hub_with(&bridge_cfg("claude-cli", &cli, "")).await;
    let mut r = hub
        .anthropic(
            json!({"model": "claude-cli/default", "max_tokens": 8, "stream": true,
                          "messages": [{"role": "user", "content": "hi"}]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let mut got = String::new();
    while !got.contains("first") {
        let chunk = tokio::time::timeout(Duration::from_secs(10), r.chunk())
            .await
            .expect("chunk in time")
            .unwrap()
            .expect("chunk");
        got.push_str(&String::from_utf8_lossy(&chunk));
    }
    let pid: u32 = std::fs::read_to_string(bin.path().join("pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(ps_state(pid).is_some(), "CLI running while streaming");
    drop(r);
    let mut gone = false;
    for _ in 0..100 {
        if ps_state(pid).is_none() {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(gone, "CLI killed and reaped after the client disconnected");
    let logs = hub.logs(1).await;
    assert!(logs[0]["route_reason"]
        .as_str()
        .unwrap()
        .contains("client closed the stream early"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn bridge_test_endpoint_reports_ok_and_errors() {
    let bin = tempfile::tempdir().unwrap();
    let ok = fixture_cli(bin.path(), "claude", "claude/success.jsonl");
    let bad = fixture_cli(bin.path(), "codex", "codex/unauthorized.jsonl");
    let hub = hub_with(&format!(
        "[bridges.claude-cli]\ncommand = \"{}\"\n[bridges.codex-cli]\ncommand = \"{}\"\n",
        ok.display(),
        bad.display()
    ))
    .await;
    let v: Value = hub
        .post("/api/bridges/claude-cli/test", json!({}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["reply"], "Hello from Claude");
    let v: Value = hub
        .post("/api/bridges/codex-cli/test", json!({}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["error"].as_str().unwrap().contains("codex login"), "{v}");
    assert_eq!(
        hub.post("/api/bridges/nope/test", json!({})).await.status(),
        404
    );
    hub.handle.shutdown().await;
}
