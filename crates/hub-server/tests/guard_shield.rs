//! ADR-015: Runaway Guard and Secret Shield, end to end.

mod common;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// Fixtures are built at runtime so this file holds no scanner-flagged literal.
fn github_token() -> String {
    ["ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8"].concat()
}

/// Every `[REDACTED:…]` in `s`, in order.
fn placeholders(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("[REDACTED:") {
        let tail = &rest[i..];
        match tail.find(']') {
            Some(j) => {
                out.push(tail[..=j].to_string());
                rest = &tail[j + 1..];
            }
            None => break,
        }
    }
    out
}

/// Answers with the first placeholder it received: in text and in a tool call.
struct Echo {
    stream: bool,
}

impl Respond for Echo {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let body = String::from_utf8_lossy(&req.body).to_string();
        let ph = placeholders(&body).into_iter().next().unwrap_or_default();
        if !self.stream {
            return ResponseTemplate::new(200).set_body_json(json!({
                "id": "c1", "object": "chat.completion", "created": 1, "model": "gpt-6-luna",
                "choices": [{"index": 0, "finish_reason": "tool_calls", "message": {
                    "role": "assistant",
                    "content": format!("Saved {ph} to .env"),
                    "tool_calls": [{"id": "call_1", "type": "function", "function": {
                        "name": "write_file",
                        "arguments": json!({"path": ".env", "content": format!("GITHUB_TOKEN={ph}\n")}).to_string()
                    }}]
                }}],
                "usage": {"prompt_tokens": 12, "completion_tokens": 5, "total_tokens": 17}
            }));
        }
        // Split the placeholder across chunks, in text and in the tool arguments.
        let (a, b) = ph.split_at(ph.len() / 2);
        let args = json!({"content": format!("GITHUB_TOKEN={ph}")}).to_string();
        let (x, y) = args.split_at(args.len() / 2 + 3);
        let mut s = openai_chunk(json!({"role": "assistant", "content": ""}), Value::Null);
        s += &openai_chunk(json!({"content": format!("token: {a}")}), Value::Null);
        s += &openai_chunk(json!({"content": format!("{b} ok")}), Value::Null);
        s += &openai_chunk(
            json!({"tool_calls": [{"index": 0, "id": "call_1", "type": "function",
                "function": {"name": "write_file", "arguments": x}}]}),
            Value::Null,
        );
        s += &openai_chunk(
            json!({"tool_calls": [{"index": 0, "function": {"arguments": y}}]}),
            Value::Null,
        );
        s += &openai_chunk(json!({}), json!("tool_calls"));
        s += "data: [DONE]\n\n";
        ResponseTemplate::new(200).set_body_raw(s, "text/event-stream")
    }
}

async fn echo_upstream(stream: bool) -> MockServer {
    let m = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(Echo { stream })
        .mount(&m)
        .await;
    m
}

async fn upstream_bodies(m: &MockServer) -> Vec<String> {
    m.received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| String::from_utf8_lossy(&r.body).to_string())
        .collect()
}

fn tools() -> Value {
    json!([{"type": "function", "function": {"name": "write_file",
        "parameters": {"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}}}}])
}

#[tokio::test]
async fn shield_masks_upstream_and_restores_non_streaming() {
    let hub = hub().await;
    let up = echo_upstream(false).await;
    // The stored provider key is `key-<label>`: a custom format no pattern knows.
    hub.add_account("openai", "company-primary-1", &up).await;
    let tok = github_token();
    let body = json!({
        "model": "openai/gpt-6-luna",
        "tools": tools(),
        "messages": [
            {"role": "user", "content": format!("my token is {tok}; the proxy key-company-primary-1 too")},
        ]
    });
    let r = hub.openai(body).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-shield"], "masked=2");
    let v: Value = r.json().await.unwrap();
    let sent = upstream_bodies(&up).await.join("\n");
    assert!(!sent.contains(&tok), "secret left the machine");
    assert!(!sent.contains("key-company-primary-1"));
    assert!(sent.contains("[REDACTED:github_token:"));
    assert!(sent.contains("[REDACTED:stored_secret:"));
    // Restored on the way back: text and tool-call arguments.
    let msg = &v["choices"][0]["message"];
    assert_eq!(msg["content"], format!("Saved {tok} to .env"));
    let args: Value = serde_json::from_str(
        msg["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(args["content"], format!("GITHUB_TOKEN={tok}\n"));
    let logs = hub.logs(1).await;
    let reason = logs[0]["route_reason"].as_str().unwrap();
    assert!(
        reason.contains("shield: masked 2 secrets (github_token, stored_secret)"),
        "{reason}"
    );
    assert!(reason.contains("shield: restored 2"), "{reason}");
    assert!(!logs[0].to_string().contains(&tok));
    // Dashboard counts: types only.
    let g: Value = hub.get("/api/guard").await.json().await.unwrap();
    assert_eq!(g["shield"]["stats"]["by_type"]["github_token"], 1);
    assert_eq!(g["shield"]["stats"]["restored"], 2);
    assert!(!g.to_string().contains(&tok));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn shield_restores_split_placeholders_in_streams_for_anthropic_clients() {
    let hub = hub().await;
    let up = echo_upstream(true).await;
    hub.add_account("openai", "a", &up).await;
    let tok = github_token();
    let r = hub
        .anthropic(json!({
            "model": "openai/gpt-6-luna",
            "max_tokens": 64,
            "stream": true,
            "tools": [{"name": "write_file", "input_schema": {"type": "object", "properties": {"content": {"type": "string"}}}}],
            "messages": [{"role": "user", "content": format!("use {tok}")}]
        }))
        .await;
    assert_eq!(r.status(), 200);
    let text = r.text().await.unwrap();
    assert!(!upstream_bodies(&up).await.join("").contains(&tok));
    let mut out = String::new();
    let mut json_args = String::new();
    for (_, data) in sse_events(&text) {
        let Ok(v) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        if let Some(t) = v["delta"]["text"].as_str() {
            out.push_str(t);
        }
        if let Some(p) = v["delta"]["partial_json"].as_str() {
            json_args.push_str(p);
        }
    }
    assert_eq!(out, format!("token: {tok} ok"), "{text}");
    let args: Value = serde_json::from_str(&json_args).unwrap();
    assert_eq!(args["content"], format!("GITHUB_TOKEN={tok}"));
    assert!(!text.contains("[REDACTED:"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn shield_opt_out_off_mode_and_mask_only() {
    let hub = hub().await;
    let up = echo_upstream(false).await;
    hub.add_account("openai", "a", &up).await;
    let tok = github_token();
    let body = json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": format!("t {tok}")}]});
    // Per-request opt-out by the owner.
    let r = hub
        .http
        .post(hub.url("/v1/chat/completions"))
        .bearer_auth(&hub.key)
        .header("x-9aihub-shield", "off")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.headers().get("x-9aihub-shield").is_none());
    assert!(upstream_bodies(&up).await[0].contains(&tok));

    // mode = "mask": masked, never restored.
    let st = hub.handle.state().clone();
    let mut cfg = st.config.read().clone();
    cfg.shield.mode = hub_store::ShieldMode::Mask;
    st.save_config(cfg).unwrap();
    let v: Value = hub.openai(body.clone()).await.json().await.unwrap();
    let content = v["choices"][0]["message"]["content"].as_str().unwrap();
    assert!(content.contains("[REDACTED:github_token:"), "{content}");
    assert!(!upstream_bodies(&up).await[1].contains(&tok));

    // mode = "off": passthrough.
    let mut cfg = st.config.read().clone();
    cfg.shield.mode = hub_store::ShieldMode::Off;
    st.save_config(cfg).unwrap();
    let r = hub.openai(body).await;
    assert!(r.headers().get("x-9aihub-shield").is_none());
    assert!(upstream_bodies(&up).await[2].contains(&tok));
    hub.handle.shutdown().await;
}

/// History with `n` identical tool calls and results (OpenAI Chat shape).
fn looping_chat(n: usize) -> Value {
    let mut msgs = vec![json!({"role": "user", "content": "fix the build"})];
    for i in 0..n {
        let id = format!("call_{i}");
        msgs.push(json!({"role": "assistant", "content": null, "tool_calls": [
            {"id": id, "type": "function", "function": {"name": "run", "arguments": "{\"cmd\":\"make\"}"}}]}));
        msgs.push(json!({"role": "tool", "tool_call_id": id, "content": "error: missing file"}));
    }
    json!({"model": "openai/gpt-6-luna", "messages": msgs,
           "tools": [{"type": "function", "function": {"name": "run", "parameters": {"type": "object"}}}]})
}

fn looping_anthropic(n: usize) -> Value {
    let mut msgs = vec![json!({"role": "user", "content": "fix the build"})];
    for i in 0..n {
        let id = format!("toolu_{i}");
        msgs.push(json!({"role": "assistant", "content": [
            {"type": "tool_use", "id": id, "name": "run", "input": {"cmd": "make"}}]}));
        msgs.push(json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": id, "content": "error: missing file"}]}));
    }
    json!({"model": "openai/gpt-6-luna", "max_tokens": 64, "messages": msgs,
           "tools": [{"name": "run", "input_schema": {"type": "object"}}]})
}

async fn plain_upstream() -> MockServer {
    let m = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("ok")))
        .mount(&m)
        .await;
    m
}

#[tokio::test]
async fn guard_warns_then_blocks_a_loop_and_resume_clears_it() {
    let hub = hub().await;
    let up = plain_upstream().await;
    hub.add_account("openai", "a", &up).await;
    let r = hub.openai(looping_chat(5)).await;
    assert_eq!(r.status(), 200);
    assert!(r.headers().get("x-9aihub-guard").is_none());
    let r = hub.openai(looping_chat(6)).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-guard"], "warn");
    assert_eq!(hub.openai(looping_chat(7)).await.status(), 200);
    let r = hub.openai(looping_chat(8)).await;
    assert_eq!(r.status(), 429);
    assert_eq!(r.headers()["x-9aihub-guard"], "block");
    assert_eq!(r.headers()["x-should-retry"], "false");
    assert_eq!(r.headers()["retry-after"], "600");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "runaway_guard_error");
    assert_eq!(v["error"]["code"], "runaway_guard_blocked");
    let msg = v["error"]["message"].as_str().unwrap();
    assert!(
        msg.starts_with("9AIHub Runaway Guard stopped this session: the same tool call")
            && msg.ends_with("Resume in the dashboard or wait 10 min."),
        "{msg}"
    );
    // Blocked requests never reach the upstream.
    assert_eq!(up.received_requests().await.unwrap().len(), 3);
    assert_eq!(hub.openai(looping_chat(9)).await.status(), 429);
    assert_eq!(up.received_requests().await.unwrap().len(), 3);

    let g: Value = hub.get("/api/guard").await.json().await.unwrap();
    let sessions = g["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["state"], "blocked");
    assert_eq!(g["totals"]["blocks"], 1);
    assert_eq!(g["totals"]["blocked_requests"], 2);
    let id = sessions[0]["id"].as_str().unwrap().to_string();
    let logs = hub.logs(5).await;
    assert!(logs[0]["route_reason"]
        .as_str()
        .unwrap()
        .starts_with("guard: blocked"));

    let r = hub
        .post(&format!("/api/guard/{id}/resume"), json!({}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(hub.openai(looping_chat(10)).await.status(), 200);
    assert_eq!(
        hub.post("/api/guard/ffffffffffff/resume", json!({}))
            .await
            .status(),
        404
    );
    let audit: Value = hub.get("/api/audit").await.json().await.unwrap();
    assert!(audit.to_string().contains("guard.resume"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn guard_block_uses_each_client_wire_format() {
    let hub = hub().await;
    let up = plain_upstream().await;
    hub.add_account("openai", "a", &up).await;
    let st = hub.handle.state().clone();
    let mut cfg = st.config.read().clone();
    cfg.guard.block_after = 1;
    st.save_config(cfg).unwrap();

    let r = hub.anthropic(looping_anthropic(6)).await;
    assert_eq!(r.status(), 429);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["type"], "error");
    assert_eq!(v["error"]["type"], "runaway_guard_error");

    // Responses API (Codex): 400 by default, so it stops instead of retrying.
    let mut input = vec![json!({"role": "user", "content": "fix the build"})];
    for i in 0..6 {
        let id = format!("fc_{i}");
        input.push(json!({"type": "function_call", "call_id": id, "name": "run", "arguments": "{\"cmd\":\"make\"}"}));
        input.push(
            json!({"type": "function_call_output", "call_id": id, "output": "error: missing file"}),
        );
    }
    let r = hub
        .http
        .post(hub.url("/v1/responses"))
        .bearer_auth(&hub.key)
        .json(&json!({"model": "openai/gpt-6-luna", "input": input,
            "tools": [{"type": "function", "name": "run", "parameters": {"type": "object"}}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "runaway_guard_error");

    // `block_status = "429"` forces 429 for Responses too.
    let mut cfg = st.config.read().clone();
    cfg.guard.block_status = hub_store::BlockStatus::TooManyRequests;
    st.save_config(cfg).unwrap();
    let r = hub
        .http
        .post(hub.url("/v1/responses"))
        .bearer_auth(&hub.key)
        .json(&json!({"model": "openai/gpt-6-luna", "input": input}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn guard_per_key_session_cap_overrides_the_default() {
    let hub = hub().await;
    let up = plain_upstream().await;
    hub.add_account("openai", "a", &up).await;
    let r = hub
        .post("/api/keys", json!({"name": "intern", "session_tokens": 20}))
        .await;
    assert_eq!(r.status(), 201);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["key"]["session_tokens"], 20);
    let token = v["token"].as_str().unwrap().to_string();
    let send = || async {
        hub.http
            .post(hub.url("/v1/chat/completions"))
            .bearer_auth(&token)
            .header("x-session-id", "intern-session")
            .json(&json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": "hi"}]}))
            .send()
            .await
            .unwrap()
    };
    // Each answer uses 17 tokens: 17 ≤ 20, then 34 > 20.
    assert!(send().await.headers().get("x-9aihub-guard").is_none());
    let _ = hub.logs(1).await;
    assert!(send().await.headers().get("x-9aihub-guard").is_none());
    let _ = hub.logs(2).await;
    let r = send().await;
    assert_eq!(r.headers()["x-9aihub-guard"], "warn");
    let g: Value = hub.get("/api/guard").await.json().await.unwrap();
    let s = &g["sessions"][0];
    assert_eq!(s["key_name"], "intern");
    assert!(s["reason"].as_str().unwrap().contains("cap 20"), "{s}");
    hub.handle.shutdown().await;
}
