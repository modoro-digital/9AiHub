//! ADR-014: session stickiness, tool-call recovery and empty-reply failover, end to end.

mod common;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn sse(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
}

async fn upstream(resp: ResponseTemplate) -> MockServer {
    let m = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(resp)
        .mount(&m)
        .await;
    m
}

fn chat(content: &str) -> Value {
    json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": content}]})
}

fn empty_stream() -> String {
    let mut s = openai_chunk(json!({"role": "assistant", "content": ""}), Value::Null);
    s += &openai_chunk(json!({}), json!("stop"));
    s += "data: [DONE]\n\n";
    s
}

async fn hits(m: &MockServer) -> usize {
    m.received_requests().await.unwrap().len()
}

#[tokio::test]
async fn empty_non_stream_reply_fails_over() {
    let hub = hub().await;
    let a = upstream(ResponseTemplate::new(200).set_body_json(openai_completion(""))).await;
    let b = upstream(ResponseTemplate::new(200).set_body_json(openai_completion("from B"))).await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;
    let r = hub.openai(chat("hi")).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-attempts"], "2");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], "from B");
    let logs = hub.logs(1).await;
    let reason = logs[0]["route_reason"].as_str().unwrap();
    assert!(reason.contains("empty reply"), "{reason}");
    // A is cooling down briefly, so the next request goes straight to B.
    let r = hub.openai(chat("another")).await;
    assert_eq!(r.status(), 200);
    assert_eq!(hits(&a).await, 1);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn empty_stream_fails_over_before_the_first_byte() {
    let hub = hub().await;
    let a = upstream(sse(empty_stream())).await;
    let b = upstream(sse(openai_stream())).await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;
    let mut body = chat("hi");
    body["stream"] = json!(true);
    let r = hub.openai(body).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-attempts"], "2");
    let text = r.text().await.unwrap();
    assert!(text.contains("Hel") && text.contains("[DONE]"), "{text}");
    assert_eq!(hits(&a).await, 1);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn empty_reply_on_the_last_attempt_is_returned() {
    let hub = hub().await;
    let a = upstream(ResponseTemplate::new(200).set_body_json(openai_completion(""))).await;
    hub.add_account("openai", "A", &a).await;
    let r = hub.openai(chat("hi")).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], "");

    let s = upstream(sse(empty_stream())).await;
    let hub2 = hub_with_one("openai", &s).await;
    let mut body = chat("hi");
    body["stream"] = json!(true);
    let r = hub2.openai(body).await;
    assert_eq!(r.status(), 200);
    assert!(r.text().await.unwrap().contains("[DONE]"));
    hub.handle.shutdown().await;
    hub2.handle.shutdown().await;
}

async fn hub_with_one(provider: &str, m: &MockServer) -> Hub {
    let h = hub().await;
    h.add_account(provider, "only", m).await;
    h
}

fn tools() -> Value {
    json!([{"type": "function", "function": {"name": "read_file",
        "parameters": {"type": "object", "properties": {"path": {"type": "string"}},
                       "required": ["path"]}}}])
}

const TEXT_CALL: &str =
    "<tool_call>\n{\"name\": \"read_file\", \"arguments\": {\"path\": \"src/main.rs\"}}\n</tool_call>";

#[tokio::test]
async fn text_tool_call_is_recovered_for_openai_and_anthropic_clients() {
    let up = upstream(ResponseTemplate::new(200).set_body_json(openai_completion(TEXT_CALL))).await;
    let hub = hub_with_one("openai", &up).await;
    let mut body = chat("open main");
    body["tools"] = tools();
    let v: Value = hub.openai(body).await.json().await.unwrap();
    let call = &v["choices"][0]["message"]["tool_calls"][0];
    assert_eq!(call["function"]["name"], "read_file", "{v}");
    assert_eq!(v["choices"][0]["finish_reason"], "tool_calls");
    let logs = hub.logs(1).await;
    assert!(logs[0]["route_reason"]
        .as_str()
        .unwrap()
        .contains("recovered 1 tool call"));

    // Same upstream answer, Anthropic client, streamed.
    let chunks: Vec<String> = TEXT_CALL
        .as_bytes()
        .chunks(9)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect();
    let mut s = openai_chunk(json!({"role": "assistant", "content": ""}), Value::Null);
    for c in chunks {
        s += &openai_chunk(json!({"content": c}), Value::Null);
    }
    s += &openai_chunk(json!({}), json!("stop"));
    s += "data: [DONE]\n\n";
    let up2 = upstream(sse(s)).await;
    let hub2 = hub_with_one("openai", &up2).await;
    let r = hub2
        .anthropic(json!({
            "model": "openai/gpt-6-luna", "max_tokens": 64, "stream": true,
            "messages": [{"role": "user", "content": "open main"}],
            "tools": [{"name": "read_file", "input_schema": {"type": "object",
                "properties": {"path": {"type": "string"}}, "required": ["path"]}}]
        }))
        .await;
    let text = r.text().await.unwrap();
    assert!(text.contains("\"tool_use\""), "{text}");
    assert!(text.contains("read_file"), "{text}");
    assert!(!text.contains("tool_call>"), "{text}");
    assert!(text.contains("\"stop_reason\":\"tool_use\""), "{text}");
    hub.handle.shutdown().await;
    hub2.handle.shutdown().await;
}

#[tokio::test]
async fn prose_and_unknown_tools_pass_through_and_switch_turns_recovery_off() {
    let prose = "I would call read_file with {\"path\": \"a\"} but I am not sure.";
    let up = upstream(ResponseTemplate::new(200).set_body_json(openai_completion(prose))).await;
    let hub = hub_with_one("openai", &up).await;
    let mut body = chat("x");
    body["tools"] = tools();
    let v: Value = hub.openai(body.clone()).await.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], prose);

    let up2 =
        upstream(ResponseTemplate::new(200).set_body_json(openai_completion(TEXT_CALL))).await;
    let hub2 = hub_with_one("openai", &up2).await;
    // Without tools in the request, the text is not touched.
    let v: Value = hub2.openai(chat("y")).await.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], TEXT_CALL);
    // Config switch off.
    let st = hub2.handle.state().clone();
    let mut cfg = st.config.read().clone();
    cfg.router.recover_tool_calls = false;
    st.save_config(cfg).unwrap();
    let v: Value = hub2.openai(body).await.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], TEXT_CALL);
    hub.handle.shutdown().await;
    hub2.handle.shutdown().await;
}

#[tokio::test]
async fn follow_up_turns_stick_to_the_same_account() {
    let hub = hub().await;
    let a = upstream(ResponseTemplate::new(200).set_body_json(openai_completion("A"))).await;
    let b = upstream(ResponseTemplate::new(200).set_body_json(openai_completion("B"))).await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;
    let turn = |first: &str, n: usize| {
        let mut msgs = vec![json!({"role": "user", "content": first})];
        for i in 0..n {
            msgs.push(json!({"role": "assistant", "content": format!("answer {i}")}));
            msgs.push(json!({"role": "user", "content": format!("follow-up {i}")}));
        }
        json!({"model": "openai/gpt-6-luna", "messages": msgs})
    };
    let who = |v: Value| {
        v["choices"][0]["message"]["content"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let x1 = who(hub
        .openai(turn("conversation X", 0))
        .await
        .json()
        .await
        .unwrap());
    let y1 = who(hub
        .openai(turn("conversation Y", 0))
        .await
        .json()
        .await
        .unwrap());
    assert_ne!(x1, y1, "new sessions still rotate");
    for n in 1..4 {
        let x = who(hub
            .openai(turn("conversation X", n))
            .await
            .json()
            .await
            .unwrap());
        assert_eq!(x, x1, "turn {n} of X stays");
        let y = who(hub
            .openai(turn("conversation Y", n))
            .await
            .json()
            .await
            .unwrap());
        assert_eq!(y, y1, "turn {n} of Y stays");
    }
    let logs = hub.logs(8).await;
    assert!(logs[0]["route_reason"]
        .as_str()
        .unwrap()
        .starts_with("sticky:"));

    // An explicit Claude Code session id wins over the prompt.
    let send = |sid: &'static str, text: &'static str| {
        hub.http
            .post(hub.url("/v1/messages"))
            .header("x-api-key", &hub.key)
            .header("anthropic-version", "2023-06-01")
            .header("x-claude-code-session-id", sid)
            .json(&json!({"model": "openai/gpt-6-luna", "max_tokens": 16,
                          "messages": [{"role": "user", "content": text}]}))
            .send()
    };
    let text_of = |v: Value| v["content"][0]["text"].as_str().unwrap().to_string();
    let s1 = text_of(send("cc-1", "one").await.unwrap().json().await.unwrap());
    for t in ["two", "three", "four"] {
        assert_eq!(
            text_of(send("cc-1", t).await.unwrap().json().await.unwrap()),
            s1
        );
    }
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn sticky_target_failing_breaks_stickiness_and_repins() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let b = upstream(ResponseTemplate::new(200).set_body_json(openai_completion("B"))).await;
    // A answers once, then is rate limited.
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("A")))
        .up_to_n_times(1)
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(429).set_body_json(
                json!({"error": {"message": "Rate limit", "type": "rate_limit_error"}}),
            ),
        )
        .mount(&a)
        .await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;
    let body = chat("same conversation");
    let v: Value = hub.openai(body.clone()).await.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], "A");
    // A fails → fall back to B within the same request, and the session moves to B.
    let v: Value = hub.openai(body.clone()).await.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], "B");
    let v: Value = hub.openai(body).await.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], "B");
    let logs = hub.logs(3).await;
    let newest = logs[0]["route_reason"].as_str().unwrap();
    assert!(newest.starts_with("sticky:"), "{newest}");
    assert_eq!(hits(&a).await, 2);
    hub.handle.shutdown().await;
}
