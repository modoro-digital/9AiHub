//! ADR-018: Claude Opus 5.6 / Sonnet 5.6 routing and append-only history.
//!
//! Opus 5.6 rejects a request whose `system`, `tools` or earlier messages differ from
//! what the model saw when it wrote a thinking block. These tests replay a
//! multi-turn agent conversation through the hub (Squeeze and Secret Shield on) and
//! check that every earlier turn reaches the upstream exactly as it was sent, or as
//! the model wrote it. Upstreams are wiremock servers; no real API is called.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// A `.env` value only the `env_secret` rule finds (it needs the `NAME=` context).
/// Built at runtime so this file holds no scanner-flagged literal.
fn db_password() -> String {
    ["Qm7", "vX2", "pL9", "tR4", "zK8"].concat()
}

fn first_placeholder(s: &str) -> String {
    let i = s.find("[REDACTED:").expect("a placeholder upstream");
    let j = s[i..].find(']').expect("placeholder end");
    s[i..=i + j].to_string()
}

/// Long `cargo test` output that Squeeze shortens.
fn test_output() -> String {
    let mut s =
        String::from("   Compiling app v0.1.0\n    Finished test target(s)\nrunning 300 tests\n");
    for i in 0..300 {
        s += &format!("test suite::case_{i} ... ok\n");
    }
    s += "\ntest result: ok. 300 passed; 0 failed; 0 ignored\n";
    s
}

/// Scripted Opus 5.6: each answer opens with a signed thinking block and quotes the
/// first placeholder it received. Turn 1's thinking is a summary that mentions the
/// placeholder (`display: "summarized"`); later ones are empty (`"omitted"`).
fn thinking(n: usize, ph: &str) -> Value {
    let text = if n == 1 {
        format!("Keep {ph} out of every log.")
    } else {
        String::new()
    };
    json!({"type": "thinking", "thinking": text, "signature": format!("sig-turn-{n}")})
}

struct Opus {
    turn: AtomicUsize,
}

impl Respond for Opus {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let n = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        let body = String::from_utf8_lossy(&req.body).to_string();
        let ph = first_placeholder(&body);
        let thinking = thinking(n, &ph);
        let (content, stop) = match n {
            1 => (
                json!([thinking,
                       {"type": "text", "text": format!("I'll keep {ph} out of the logs and run the tests.")},
                       {"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "cargo test"}}]),
                "tool_use",
            ),
            _ => (
                json!([thinking, {"type": "text", "text": format!("All 300 tests pass. Rotate {ph} soon.")}]),
                "end_turn",
            ),
        };
        ResponseTemplate::new(200).set_body_json(json!({
            "id": format!("msg_{n}"), "type": "message", "role": "assistant",
            "model": "claude-opus-5-6", "content": content,
            "stop_reason": stop, "stop_sequence": null,
            "usage": {"input_tokens": 100, "output_tokens": 20}
        }))
    }
}

async fn upstream<R: Respond + 'static>(r: R) -> MockServer {
    let m = MockServer::start().await;
    Mock::given(method("POST")).respond_with(r).mount(&m).await;
    m
}

async fn bodies(m: &MockServer) -> Vec<Value> {
    m.received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

fn canon(v: &Value) -> String {
    serde_json::to_string(v).unwrap()
}

#[tokio::test]
async fn multi_turn_history_reaches_opus_5_6_unchanged_with_squeeze_and_shield() {
    let hub = hub().await;
    let up = upstream(Opus {
        turn: AtomicUsize::new(0),
    })
    .await;
    hub.add_account("anthropic", "work", &up).await;
    let pw = db_password();
    let system = json!([{"type": "text", "text": "You are a coding agent."}]);
    let tools = json!([{"name": "Bash", "description": "Run a shell command",
        "input_schema": {"type": "object", "properties": {"command": {"type": "string"}}, "required": ["command"]}}]);
    let mut messages = vec![json!({"role": "user", "content": [
        {"type": "text", "text": format!("My .env:\nDB_PASSWORD={pw}\nPlease run the tests.")}
    ]})];
    let output = test_output();
    for turn in 1..=3 {
        let r = hub
            .anthropic(json!({
                "model": "claude-opus-5-6", "max_tokens": 4096,
                "system": system, "tools": tools, "messages": messages,
            }))
            .await;
        assert_eq!(r.status(), 200, "turn {turn}");
        assert_eq!(r.headers()["x-9aihub-route"], "anthropic/claude-opus-5-6");
        let v: Value = r.json().await.unwrap();
        // The client gets the real value back (mask_restore) and the thinking block as is.
        let content = v["content"].clone();
        // Thinking is signed: never restored, even when it holds a placeholder.
        let ph = first_placeholder(&canon(&bodies(&up).await[0]));
        assert_eq!(content[0], thinking(turn, &ph));
        if turn < 3 {
            assert!(content[1]["text"].as_str().unwrap().contains(&pw));
        }
        messages.push(json!({"role": "assistant", "content": content}));
        messages.push(match turn {
            1 => json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": [{"type": "text", "text": output}]}
            ]}),
            _ => json!({"role": "user", "content": [{"type": "text", "text": "Thanks, what next?"}]}),
        });
    }

    let sent = bodies(&up).await;
    assert_eq!(sent.len(), 3);
    let raw: Vec<String> = sent.iter().map(canon).collect();
    for (k, b) in sent.iter().enumerate() {
        assert_eq!(b["model"], "claude-opus-5-6");
        assert!(
            !raw[k].contains(&pw),
            "secret left the machine on turn {}",
            k + 1
        );
        assert_eq!(canon(&b["system"]), canon(&sent[0]["system"]));
        assert_eq!(canon(&b["tools"]), canon(&sent[0]["tools"]));
    }
    // Every turn: the earlier messages are byte for byte what the previous request
    // sent, and the assistant turn is byte for byte what the model wrote (placeholder
    // included, thinking block and signature untouched).
    let replies: Vec<Value> = (1..=2)
        .map(|n| {
            let ph = first_placeholder(&raw[0]);
            let thinking = thinking(n, &ph);
            match n {
                1 => json!([thinking,
                    {"type": "text", "text": format!("I'll keep {ph} out of the logs and run the tests.")},
                    {"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "cargo test"}}]),
                _ => json!([thinking, {"type": "text", "text": format!("All 300 tests pass. Rotate {ph} soon.")}]),
            }
        })
        .collect();
    for k in 1..3 {
        let prev = sent[k - 1]["messages"].as_array().unwrap();
        let cur = sent[k]["messages"].as_array().unwrap();
        assert_eq!(cur.len(), prev.len() + 2);
        for (i, m) in prev.iter().enumerate() {
            assert_eq!(
                canon(&cur[i]),
                canon(m),
                "turn {}: message {i} changed",
                k + 1
            );
        }
        assert_eq!(
            canon(&cur[prev.len()]),
            canon(&json!({"role": "assistant", "content": replies[k - 1]})),
            "turn {}: the model's own answer changed",
            k + 1
        );
    }
    // Squeeze did shorten the tool result, the same way on turns 2 and 3.
    let result = |b: &Value| b["messages"][2]["content"][0]["content"][0]["text"].clone();
    let squeezed = result(&sent[1]);
    assert!(squeezed.as_str().unwrap().len() < output.len(), "squeezed");
    assert_eq!(result(&sent[2]), squeezed);
    hub.handle.shutdown().await;
}

/// The model answers with text that looks exactly like a tool call.
fn json_call_text() -> String {
    "<tool_call>\n{\"name\": \"Bash\", \"arguments\": {\"command\": \"ls\"}}\n</tool_call>".into()
}

fn bash_tool() -> Value {
    json!([{"name": "Bash", "input_schema": {"type": "object",
        "properties": {"command": {"type": "string"}}, "required": ["command"]}}])
}

async fn json_text_upstream(model: &str, stream: bool) -> MockServer {
    let text = json_call_text();
    let body = if stream {
        let mut s = anthropic_event(
            "message_start",
            json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant",
                "model": model, "content": [], "stop_reason": null, "usage": {"input_tokens": 5, "output_tokens": 1}}}),
        );
        s += &anthropic_event(
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        );
        s += &anthropic_event(
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}}),
        );
        s += &anthropic_event(
            "content_block_stop",
            json!({"type": "content_block_stop", "index": 0}),
        );
        s += &anthropic_event(
            "message_delta",
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null}, "usage": {"output_tokens": 9}}),
        );
        s += &anthropic_event("message_stop", json!({"type": "message_stop"}));
        ResponseTemplate::new(200).set_body_raw(s, "text/event-stream")
    } else {
        let mut v = anthropic_message(&text);
        v["model"] = json!(model);
        ResponseTemplate::new(200).set_body_json(v)
    };
    let m = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(body)
        .mount(&m)
        .await;
    m
}

async fn has_tool_use(r: reqwest::Response, stream: bool) -> bool {
    let body = r.text().await.unwrap();
    if stream {
        sse_events(&body)
            .iter()
            .any(|(_, d)| d.contains("\"tool_use\""))
    } else {
        let v: Value = serde_json::from_str(&body).unwrap();
        v["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["type"] == "tool_use")
    }
}

#[tokio::test]
async fn tool_call_recovery_is_off_for_history_immutable_models() {
    for stream in [false, true] {
        for (model, recovered) in [("claude-opus-5-6", false), ("claude-haiku-5-5", true)] {
            let hub = hub().await;
            let up = json_text_upstream(model, stream).await;
            hub.add_account("anthropic", "work", &up).await;
            let r = hub
                .anthropic(json!({
                    "model": model, "max_tokens": 256, "stream": stream, "tools": bash_tool(),
                    "messages": [{"role": "user", "content": "list files"}],
                }))
                .await;
            assert_eq!(r.status(), 200);
            assert_eq!(
                has_tool_use(r, stream).await,
                recovered,
                "{model} stream={stream}"
            );
            hub.handle.shutdown().await;
        }
    }
}

#[tokio::test]
async fn profiles_prefer_the_5_6_models() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("ok")))
        .mount(&up)
        .await;
    hub.add_account("anthropic", "work", &up).await;
    for (requested, expected) in [
        ("claude-opus-5-6", "claude-opus-5-6"),
        ("anthropic/claude-sonnet-5-6", "claude-sonnet-5-6"),
        ("hub/balanced", "claude-sonnet-5-6"),
    ] {
        let r = hub
            .anthropic(json!({"model": requested, "max_tokens": 64,
                "messages": [{"role": "user", "content": "hi"}]}))
            .await;
        assert_eq!(r.status(), 200, "{requested}");
        assert_eq!(
            r.headers()["x-9aihub-route"],
            format!("anthropic/{expected}").as_str(),
            "{requested}"
        );
    }
    let sent = bodies(&up).await;
    let models: Vec<&str> = sent.iter().map(|b| b["model"].as_str().unwrap()).collect();
    assert_eq!(
        models,
        ["claude-opus-5-6", "claude-sonnet-5-6", "claude-sonnet-5-6"]
    );
    hub.handle.shutdown().await;
}
