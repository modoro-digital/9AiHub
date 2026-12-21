//! `POST /v1/responses` (OpenAI Responses API, ADR-006) end to end against
//! wiremock upstreams: Codex CLI talks to any provider through the hub.

mod common;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CODEX_UA: &str = "codex_cli_rs/0.77.0 (Mac OS 15.5.0; arm64) iTerm.app/3.6.1";

async fn responses(hub: &Hub, body: Value) -> reqwest::Response {
    hub.http
        .post(hub.url("/v1/responses"))
        .bearer_auth(&hub.key)
        .header("user-agent", CODEX_UA)
        .json(&body)
        .send()
        .await
        .expect("send")
}

fn sse(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
}

/// (event, data) pairs; asserts the Responses framing (`event:` == `type`,
/// `sequence_number` counting from 0).
fn events(body: &str) -> Vec<(String, Value)> {
    sse_events(body)
        .into_iter()
        .enumerate()
        .map(|(i, (e, d))| {
            let e = e.expect("event name");
            let v: Value = serde_json::from_str(&d).expect("json data");
            assert_eq!(v["type"], e.as_str());
            assert_eq!(v["sequence_number"], i, "sequence_number");
            (e, v)
        })
        .collect()
}

#[tokio::test]
async fn non_stream_to_openai_chat_upstream() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(openai_completion("Hello from OpenAI")),
        )
        .expect(1)
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;

    let r = responses(
        &hub,
        json!({"model": "openai/gpt-6-luna", "instructions": "Be brief.",
               "input": [{"role": "user", "content": [{"type": "input_text", "text": "hi"}]}],
               "store": false, "max_output_tokens": 64}),
    )
    .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-route"], "openai/gpt-6-luna");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["object"], "response");
    assert_eq!(v["status"], "completed");
    assert!(v["id"].as_str().unwrap().starts_with("resp_"));
    assert_eq!(v["output"][0]["type"], "message");
    assert_eq!(v["output"][0]["content"][0]["type"], "output_text");
    assert_eq!(v["output"][0]["content"][0]["text"], "Hello from OpenAI");
    assert_eq!(v["usage"]["input_tokens"], 12);
    assert_eq!(v["usage"]["output_tokens"], 5);

    let sent: Value =
        serde_json::from_slice(&up.received_requests().await.unwrap()[0].body).unwrap();
    assert_eq!(sent["model"], "gpt-6-luna");
    assert_eq!(sent["messages"][0]["role"], "system");
    assert_eq!(sent["messages"][0]["content"], "Be brief.");
    assert_eq!(sent["messages"][1]["content"], "hi");
    assert_eq!(sent["max_tokens"], 64);
    // Responses-only fields never leak upstream.
    assert!(sent.get("store").is_none() && sent.get("input").is_none());

    let logs = hub.logs(1).await;
    assert_eq!(logs[0]["status"], 200);
    assert_eq!(logs[0]["client"], "codex");
    assert_eq!(logs[0]["client_format"], "openai-responses");
    assert_eq!(logs[0]["provider"], "openai");
    assert_eq!(logs[0]["input_tokens"], 12);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn stream_tool_call_via_anthropic_upstream() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(sse(anthropic_tool_stream()))
        .expect(1)
        .mount(&up)
        .await;
    hub.add_account("anthropic", "a", &up).await;

    let r = responses(
        &hub,
        json!({
            "model": "anthropic/claude-haiku-5-5",
            "stream": true,
            "store": false,
            "include": ["reasoning.encrypted_content"],
            "parallel_tool_calls": false,
            "tool_choice": "auto",
            "input": [{"type": "message", "role": "user",
                       "content": [{"type": "input_text", "text": "Weather in Paris?"}]}],
            "tools": [
                {"type": "function", "name": "get_weather", "strict": false,
                 "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}},
                {"type": "web_search"}
            ]
        }),
    )
    .await;
    assert_eq!(r.status(), 200);
    assert!(r.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    assert!(r.headers()["x-9aihub-warning"]
        .to_str()
        .unwrap()
        .contains("web_search"));
    let body = r.text().await.unwrap();
    assert!(!body.contains("[DONE]"));
    let evs = events(&body);
    let names: Vec<&str> = evs.iter().map(|(e, _)| e.as_str()).collect();
    assert_eq!(names.first(), Some(&"response.created"));
    assert_eq!(names.last(), Some(&"response.completed"));
    let text: String = evs
        .iter()
        .filter(|(e, _)| e == "response.output_text.delta")
        .map(|(_, d)| d["delta"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(text, "Let me check.");
    let args: String = evs
        .iter()
        .filter(|(e, _)| e == "response.function_call_arguments.delta")
        .map(|(_, d)| d["delta"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(args, "{\"city\":\"Paris\"}");
    let done = &evs.last().unwrap().1["response"];
    let call = &done["output"][1];
    assert_eq!(call["type"], "function_call");
    assert_eq!(call["name"], "get_weather");
    assert_eq!(call["call_id"], "toolu_1");
    assert_eq!(call["arguments"], "{\"city\":\"Paris\"}");
    assert_eq!(done["usage"]["input_tokens"], 20);
    assert_eq!(done["usage"]["output_tokens"], 15);

    // Upstream got an Anthropic request with the function tool only.
    let sent: Value =
        serde_json::from_slice(&up.received_requests().await.unwrap()[0].body).unwrap();
    assert_eq!(sent["stream"], true);
    assert_eq!(sent["tools"].as_array().unwrap().len(), 1);
    assert_eq!(sent["tools"][0]["name"], "get_weather");

    let logs = hub.logs(1).await;
    assert_eq!(logs[0]["status"], 200);
    assert_eq!(logs[0]["stream"], true);
    assert_eq!(logs[0]["client_format"], "openai-responses");
    assert_eq!(logs[0]["output_tokens"], 15);
    assert!(logs[0]["ttft_ms"].is_u64());

    // Codex's next turn: the function_call item plus its output, stateless.
    up.reset().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("Sunny.")))
        .mount(&up)
        .await;
    let r = responses(
        &hub,
        json!({
            "model": "anthropic/claude-haiku-5-5",
            "input": [
                {"type": "message", "role": "user", "content": "Weather in Paris?"},
                call,
                {"type": "function_call_output", "call_id": "toolu_1", "output": "22C, sunny"}
            ],
            "tools": [{"type": "function", "name": "get_weather",
                       "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}}]
        }),
    )
    .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["output"][0]["content"][0]["text"], "Sunny.");
    let reqs = up.received_requests().await.unwrap();
    let sent: Value = serde_json::from_slice(&reqs[0].body).unwrap();
    let msgs = sent["messages"].as_array().unwrap();
    assert_eq!(msgs[1]["content"][0]["type"], "tool_use");
    assert_eq!(msgs[1]["content"][0]["id"], "toolu_1");
    assert_eq!(msgs[2]["content"][0]["type"], "tool_result");
    assert_eq!(msgs[2]["content"][0]["tool_use_id"], "toolu_1");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn errors_are_in_responses_format() {
    let hub = hub().await;

    // Stateful request → 400, OpenAI error body, logged.
    let r = responses(
        &hub,
        json!({"model": "hub/balanced", "input": "hi", "previous_response_id": "resp_1"}),
    )
    .await;
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "invalid_request_error");
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("previous_response_id"));
    let logs = hub.logs(1).await;
    assert_eq!(logs[0]["status"], 400);
    assert_eq!(logs[0]["client_format"], "openai-responses");

    // Missing key → 401 in the same shape.
    let r = hub
        .http
        .post(hub.url("/v1/responses"))
        .json(&json!({"model": "m", "input": "hi"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "authentication_error");

    // Unknown sub-path (e.g. GET /v1/responses/{id}, which needs storage) → 404.
    let r = hub.get_proxy("/v1/responses/resp_123").await;
    assert_eq!(r.status(), 404);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "invalid_request_error");

    // Every upstream rate limited → 429 with Retry-After, OpenAI error body.
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "7")
                .set_body_json(
                    json!({"error": {"message": "slow down", "type": "rate_limit_error"}}),
                ),
        )
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;
    let r = responses(
        &hub,
        json!({"model": "openai/gpt-6-luna", "input": "hi", "stream": true}),
    )
    .await;
    assert_eq!(r.status(), 429);
    assert!(r.headers().contains_key("retry-after"));
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "rate_limit_error");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn squeeze_applies_to_function_call_output() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("done")))
        .mount(&up)
        .await;
    hub.add_account("anthropic", "a", &up).await;
    let mut log = String::new();
    for i in 0..300 {
        log.push_str(&format!(
            "\u{1b}[32m   Compiling\u{1b}[0m crate-{} v0.1.0 (/src/crate)\n",
            i % 3
        ));
    }
    log.push_str("error[E0425]: cannot find value `x` in this scope\n");
    let r = responses(
        &hub,
        json!({
            "model": "anthropic/claude-haiku-5-5",
            "input": [
                {"role": "user", "content": "build it"},
                {"type": "function_call", "call_id": "c1", "name": "shell",
                 "arguments": "{\"command\":[\"bash\",\"-lc\",\"cargo build\"]}"},
                {"type": "function_call_output", "call_id": "c1", "output": log}
            ],
            "tools": [{"type": "function", "name": "shell",
                       "parameters": {"type": "object", "properties": {"command": {"type": "array"}}}}]
        }),
    )
    .await;
    assert_eq!(r.status(), 200);
    let sent = up.received_requests().await.unwrap();
    assert!(
        sent[0].body.len() < log.len(),
        "upstream body was squeezed ({} vs {})",
        sent[0].body.len(),
        log.len()
    );
    let body = String::from_utf8_lossy(&sent[0].body).to_string();
    assert!(body.contains("E0425"), "the error line survives");
    let logs = hub.logs(1).await;
    assert!(logs[0]["squeeze_saved_tokens"].as_u64().unwrap() > 100);
    hub.handle.shutdown().await;
}
