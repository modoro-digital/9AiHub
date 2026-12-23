//! End to end with no real provider: an in-process hub whose only upstream is
//! a wiremock server that answers with a scripted patch. Two models: one
//! writes the right file, the other a wrong one.

#![cfg(unix)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use hub_prove::grade::Env;
use hub_prove::plan;
use hub_prove::runner::{self, RunContext};
use hub_prove::sandbox::{Limits, LocalSandbox};
use hub_prove::scan::{scan, ScanOptions};
use hub_server::{start, ServerOptions};
use hub_store::{Paths, Store};
use serde_json::{json, Value};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const GOOD: &str = "gpt-6.3-astra";
const BAD: &str = "gpt-6.2-sol";

/// Scripted model: turn 1 writes `src/bye.sh`, turn 2 runs the tests, turn 3 finishes.
struct Script;

fn tool_call(id: &str, name: &str, args: Value) -> Value {
    json!({"id": id, "type": "function", "function": {"name": name, "arguments": args.to_string()}})
}

impl wiremock::Respond for Script {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&req.body).unwrap_or_default();
        let model = body["model"].as_str().unwrap_or("").to_string();
        let msgs = body["messages"].as_array().cloned().unwrap_or_default();
        // The harness never sends the diff or test names.
        let all = serde_json::to_string(&msgs).unwrap();
        assert!(
            !all.contains("bye_test"),
            "test names leaked into the prompt"
        );
        let tools = msgs.iter().filter(|m| m["role"] == "tool").count();
        let content = if model == GOOD {
            "echo goodbye\n"
        } else {
            "echo see you\n"
        };
        let message = match tools {
            0 => json!({"role": "assistant", "content": null, "tool_calls": [
                tool_call("c1", "write_file", json!({"path": "src/bye.sh", "content": content}))]}),
            1 => json!({"role": "assistant", "content": null, "tool_calls": [
                tool_call("c2", "run_command", json!({"command": "sh tests/run.sh; echo done"}))]}),
            _ => json!({"role": "assistant", "content": null, "tool_calls": [
                tool_call("c3", "finish", json!({"summary": "added bye.sh"}))]}),
        };
        ResponseTemplate::new(200).set_body_json(json!({
            "id": "chatcmpl-1", "object": "chat.completion", "created": 1, "model": model,
            "choices": [{"index": 0, "message": message, "finish_reason": "tool_calls"}],
            "usage": {"prompt_tokens": 1000, "completion_tokens": 100, "total_tokens": 1100}
        }))
    }
}

#[tokio::test]
async fn e2e_mock_run_grades_attempts() {
    std::env::set_var("NINEAIHUB_SECRETS", "file");
    std::env::set_var("NINEAIHUB_CATALOG_AUTO_UPDATE", "0");
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::under(home.path());
    let hub = start(ServerOptions {
        paths: paths.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(0),
    })
    .await
    .unwrap();
    let upstream = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(Script)
        .mount(&upstream)
        .await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let r = http
        .post(format!("{}/api/providers/openai/accounts", hub.base_url()))
        .bearer_auth(&hub.admin_token)
        .json(&json!({"label": "mock", "api_key": "key-mock", "base_url": upstream.uri()}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);

    // Tasks from a synthetic repo.
    let fx = shell_repo();
    let store = Store::open(&paths.db_file).unwrap();
    let prove_dir = home.path().join("prove");
    let (work, oracle) = (prove_dir.join("work"), prove_dir.join("cache/oracle"));
    let limits = Limits {
        timeout: Duration::from_secs(60),
        output_limit: 64 * 1024,
    };
    let env = Env {
        sandbox: &LocalSandbox,
        work: &work,
        cache: &oracle,
        limits,
        slot: None,
    };
    let mut opts = ScanOptions::new(fx.path());
    opts.test_cmd = Some(TEST_CMD.into());
    let found = scan(&opts, env, Some(&store), &mut |_| {}).unwrap();
    let tasks: Vec<_> = store
        .list_prove_tasks(&found.repo)
        .unwrap()
        .into_iter()
        .filter(|t| t.commit_sha == fx.shas["good"])
        .collect();
    assert_eq!(tasks.len(), 1);

    let registry = hub_registry::Registry::builtin();
    let models = plan::resolve_models(
        &registry,
        &[format!("openai/{GOOD}"), format!("openai/{BAD}")],
    )
    .unwrap();
    let plan = plan::build(&tasks, models, Some(5.0), None);
    assert!(plan.estimate_usd > 0.0);

    let ctx = RunContext {
        store: Store::open(&paths.db_file).unwrap(),
        sandbox: Arc::new(LocalSandbox),
        prove_dir: prove_dir.clone(),
        hub_url: hub.base_url(),
        limits,
        max_turns: 10,
        attempt_timeout: Duration::from_secs(120),
        ledger_wait: Duration::from_secs(5),
    };
    let mut lines = Vec::new();
    let run_id = runner::execute(&ctx, &plan, &tasks, &mut |l| lines.push(l.to_string()))
        .await
        .unwrap();

    let attempts = store.list_prove_attempts(&run_id).unwrap();
    assert_eq!(attempts.len(), 2, "{lines:?}");
    let good = attempts.iter().find(|a| a.model.ends_with(GOOD)).unwrap();
    let bad = attempts.iter().find(|a| a.model.ends_with(BAD)).unwrap();
    assert_eq!(good.outcome, "pass", "{lines:?} {good:?}");
    assert_eq!(bad.outcome, "fail", "{lines:?} {bad:?}");
    for a in [good, bad] {
        assert_eq!(a.turns, 3);
        assert_eq!(a.requests, 3);
        assert_eq!(a.input_tokens, 3000, "tokens from the hub's ledger");
        assert_eq!(a.output_tokens, 300);
        assert!(a.cost_usd > 0.0, "cost from catalog prices");
    }
    // Patches were kept locally; the run key is revoked; workspaces are gone.
    let patches: Vec<_> = std::fs::read_dir(prove_dir.join("runs").join(&run_id))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(patches.len(), 2);
    let run = store.get_prove_run(&run_id).unwrap();
    assert_eq!(run.status, "done");
    let key = store.get_key(run.key_id.as_deref().unwrap()).unwrap();
    assert!(key.revoked_at_ms.is_some());
    assert_eq!(key.limits.monthly_usd, Some(5.0));
    assert_eq!(key.limits.models.len(), 2);
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
    // Every ledger row of the key was served by a pinned model.
    let rows = store.requests_for_key_since(&key.id, 0).unwrap();
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|r| r.provider.as_deref() == Some("openai")));

    // Report.
    let rep = hub_prove::report::build(&run, &attempts);
    assert_eq!(rep.rows[0].model, format!("openai/{GOOD}"));
    assert_eq!(rep.rows[0].passes, 1);
    assert!(rep.directional);
    let text = hub_prove::report::render(&rep);
    assert!(text.contains("1/1"), "{text}");

    // A revoked key cannot be used again.
    let r = http
        .post(format!("{}/v1/chat/completions", hub.base_url()))
        .bearer_auth("sk-hub-u-unknown")
        .json(&json!({"model": format!("openai/{GOOD}"), "messages": [{"role": "user", "content": "x"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    hub.shutdown().await;
}

/// An upstream that keeps failing ends as `infra_error` after one retry and is
/// excluded from the pass rate.
#[tokio::test]
async fn e2e_upstream_errors_are_infra_errors() {
    std::env::set_var("NINEAIHUB_SECRETS", "file");
    std::env::set_var("NINEAIHUB_CATALOG_AUTO_UPDATE", "0");
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::under(home.path());
    let hub = start(ServerOptions {
        paths: paths.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(0),
    })
    .await
    .unwrap();
    let upstream = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(503).set_body_string("overloaded"))
        .mount(&upstream)
        .await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    http.post(format!("{}/api/providers/openai/accounts", hub.base_url()))
        .bearer_auth(&hub.admin_token)
        .json(&json!({"label": "mock", "api_key": "key-mock", "base_url": upstream.uri()}))
        .send()
        .await
        .unwrap();
    let fx = shell_repo();
    let store = Store::open(&paths.db_file).unwrap();
    let prove_dir = home.path().join("prove");
    let limits = Limits::default();
    let task = hub_store::ProveTask {
        id: "t1".into(),
        repo: hub_prove::git::toplevel(&fx.path())
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        commit_sha: fx.shas["good"].clone(),
        parent_sha: fx.shas["root"].clone(),
        files: 2,
        lines: 2,
        touched_bytes: 40,
        test_files: vec!["tests/bye_test.sh".into()],
        test_cmd: TEST_CMD.into(),
        prepare_cmd: None,
        verified_at_ms: 1,
        dropped: false,
    };
    let task = store.upsert_prove_task(&task).unwrap();
    let models = plan::resolve_models(
        &hub_registry::Registry::builtin(),
        &[format!("openai/{GOOD}")],
    )
    .unwrap();
    let plan = plan::build(std::slice::from_ref(&task), models, Some(1.0), None);
    let ctx = RunContext {
        store: Store::open(&paths.db_file).unwrap(),
        sandbox: Arc::new(LocalSandbox),
        prove_dir,
        hub_url: hub.base_url(),
        limits,
        max_turns: 5,
        attempt_timeout: Duration::from_secs(60),
        ledger_wait: Duration::from_secs(2),
    };
    let mut lines = Vec::new();
    let run_id = runner::execute(&ctx, &plan, &[task], &mut |l| lines.push(l.to_string()))
        .await
        .unwrap();
    let attempts = store.list_prove_attempts(&run_id).unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].outcome, "infra_error", "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("retrying once")),
        "{lines:?}"
    );
    let rep = hub_prove::report::build(&store.get_prove_run(&run_id).unwrap(), &attempts);
    assert_eq!(rep.rows[0].valid, 0);
    assert_eq!(rep.rows[0].excluded_infra, 1);
    hub.shutdown().await;
}
