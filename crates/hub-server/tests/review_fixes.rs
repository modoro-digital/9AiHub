//! Regression tests for the 2026-12-21 QA and security review findings.

mod common;

use std::time::{Duration, Instant};

use common::*;
use reqwest::Method;
use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn sse(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
}

fn chat(model: &str, stream: bool) -> Value {
    json!({"model": model, "max_tokens": 50, "stream": stream,
           "messages": [{"role": "user", "content": "hi"}]})
}

fn openai_part(text: &str) -> Vec<u8> {
    openai_chunk(json!({"content": text}), Value::Null).into_bytes()
}

async fn wait_log(hub: &Hub, pred: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..100 {
        let rows = hub.logs(0).await;
        if let Some(r) = rows.iter().find(|r| pred(r)) {
            return r.clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no matching log row");
}

// ------------------------------------------------------- Q2: truncated streams

#[tokio::test]
async fn stream_cut_after_commit_reports_error_not_clean_end() {
    let hub = hub().await;
    let mut steps = vec![
        Step::Send(
            openai_chunk(json!({"role": "assistant", "content": ""}), Value::Null).into_bytes(),
        ),
        Step::Send(openai_part("part")),
        Step::Sleep(Duration::from_millis(100)),
        Step::Send(openai_part("ial")),
    ];
    steps.push(Step::Sleep(Duration::from_millis(50)));
    // Clean EOF without finish_reason or [DONE].
    let up = scripted_upstream("text/event-stream", false, steps).await;
    let id = hub.add_account_url("openai", "A", &up).await;
    let r = hub.anthropic(chat("openai/gpt-6-luna", true)).await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    let evs = sse_events(&body);
    let names: Vec<&str> = evs.iter().filter_map(|(e, _)| e.as_deref()).collect();
    assert!(body.contains("part") && body.contains("ial"), "{body}");
    assert!(names.contains(&"error"), "{names:?}");
    assert!(!names.contains(&"message_stop"), "no clean end: {names:?}");
    assert!(!body.contains("end_turn"), "{body}");
    let row = wait_log(&hub, |r| r["status"] == 502).await;
    assert_eq!(row["error"], "upstream stream ended unexpectedly");
    // Reported to the router as a transient failure.
    let h = hub.health(&id).await;
    assert_eq!(h["state"], "cooldown");
    assert_eq!(h["failures"], 1);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn stream_cut_mid_way_by_connection_reset_is_an_error() {
    let hub = hub().await;
    let up = scripted_upstream(
        "text/event-stream",
        true,
        vec![
            Step::Send(openai_part("Hello")),
            Step::Sleep(Duration::from_millis(100)),
            // Socket closes without the terminating 0-length chunk.
        ],
    )
    .await;
    hub.add_account_url("openai", "A", &up).await;
    let r = hub.openai(chat("openai/gpt-6-luna", true)).await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    assert!(body.contains("Hello"));
    assert!(body.contains("\"error\""), "{body}");
    assert!(!body.contains("\"finish_reason\":\"stop\""), "{body}");
    let row = wait_log(&hub, |r| r["status"] == 502).await;
    assert!(row["error"].as_str().unwrap().contains("upstream"), "{row}");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn role_only_stream_then_eof_falls_back() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    // A: a role-only chunk (Start, no content) and then EOF: nothing committed.
    let truncated = openai_chunk(json!({"role": "assistant", "content": ""}), Value::Null)
        + &openai_chunk(json!({"content": ""}), Value::Null);
    Mock::given(method("POST"))
        .respond_with(sse(truncated))
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(sse(openai_stream()))
        .mount(&b)
        .await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;
    let r = hub.openai(chat("openai/gpt-6-luna", true)).await;
    assert_eq!(r.headers()["x-9aihub-attempts"], "2");
    let body = r.text().await.unwrap();
    assert!(body.contains("Hel") && body.contains("[DONE]"), "{body}");
    hub.handle.shutdown().await;
}

// ------------------------------------------- Q4: commit on first content event

#[tokio::test]
async fn role_only_chunk_then_error_falls_back() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    let mut s = openai_chunk(json!({"role": "assistant", "content": ""}), Value::Null);
    s += &format!(
        "data: {}\n\n",
        json!({"error": {"message": "backend busy", "type": "server_error"}})
    );
    Mock::given(method("POST"))
        .respond_with(sse(s))
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(sse(openai_stream()))
        .mount(&b)
        .await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;
    let r = hub.anthropic(chat("openai/gpt-6-luna", true)).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-attempts"], "2");
    let body = r.text().await.unwrap();
    assert!(
        body.contains("Hel") && !body.contains("backend busy"),
        "{body}"
    );
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn message_start_then_overloaded_falls_back_and_keeps_type() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let mut s = anthropic_event(
        "message_start",
        json!({"type": "message_start", "message": {"id": "m", "type": "message", "role": "assistant",
               "model": "claude-haiku-5-5", "content": [], "usage": {"input_tokens": 3, "output_tokens": 1}}}),
    );
    s += &anthropic_event(
        "error",
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
    );
    Mock::given(method("POST"))
        .respond_with(sse(s))
        .mount(&a)
        .await;
    hub.add_account("anthropic", "A", &a).await;
    // Single account: no fallback left → the client gets 529 overloaded_error
    // (not a 200 + api_error frame).
    let r = hub
        .anthropic(chat("anthropic/claude-haiku-5-5", true))
        .await;
    assert_eq!(r.status(), 529);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "overloaded_error");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn mid_stream_upstream_error_keeps_its_type() {
    let hub = hub().await;
    let delta = |t: &str| {
        anthropic_event(
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": t}}),
        )
        .into_bytes()
    };
    let up = scripted_upstream(
        "text/event-stream",
        false,
        vec![
            Step::Send(
                anthropic_event(
                    "message_start",
                    json!({"type": "message_start", "message": {"id": "m", "model": "claude-haiku-5-5",
                           "usage": {"input_tokens": 3, "output_tokens": 1}}}),
                )
                .into_bytes(),
            ),
            Step::Send(
                anthropic_event(
                    "content_block_start",
                    json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
                )
                .into_bytes(),
            ),
            Step::Send(delta("Hi")),
            Step::Sleep(Duration::from_millis(100)),
            Step::Send(
                anthropic_event(
                    "error",
                    json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
                )
                .into_bytes(),
            ),
        ],
    )
    .await;
    hub.add_account_url("anthropic", "A", &up).await;
    let r = hub
        .anthropic(chat("anthropic/claude-haiku-5-5", true))
        .await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    let err = sse_events(&body)
        .into_iter()
        .find(|(e, _)| e.as_deref() == Some("error"))
        .expect("error frame");
    let v: Value = serde_json::from_str(&err.1).unwrap();
    assert_eq!(v["error"]["type"], "overloaded_error");
    hub.handle.shutdown().await;
}

// ------------------------------------------------ Q5: cooldowns, Retry-After

#[tokio::test]
async fn single_account_transient_cooldown_still_tries_the_account() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("blip"))
        .up_to_n_times(1)
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("back")))
        .mount(&a)
        .await;
    hub.add_account("openai", "A", &a).await;
    let r = hub.openai(chat("openai/gpt-6-luna", false)).await;
    assert_eq!(r.status(), 503);
    // Within the 5 s cooldown: tried anyway instead of an instant local 503.
    let r = hub.openai(chat("openai/gpt-6-luna", false)).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["choices"][0]["message"]["content"], "back");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn rate_limit_forwards_retry_after_and_cooling_answers_429() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "7")
                .set_body_json(
                    json!({"error": {"message": "slow down", "type": "rate_limit_error"}}),
                ),
        )
        .expect(1)
        .mount(&a)
        .await;
    hub.add_account("anthropic", "A", &a).await;
    let r = hub
        .anthropic(chat("anthropic/claude-haiku-5-5", false))
        .await;
    assert_eq!(r.status(), 429);
    assert_eq!(r.headers()["retry-after"], "7");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "rate_limit_error");
    // Next request while cooling down: local 429 with the remaining time, no upstream call.
    let r = hub
        .anthropic(chat("anthropic/claude-haiku-5-5", false))
        .await;
    assert_eq!(r.status(), 429);
    let secs: u64 = r.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=7).contains(&secs), "{secs}");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "rate_limit_error");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn upstream_529_maps_to_overloaded_529() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(529).set_body_json(
            json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
        ))
        .mount(&a)
        .await;
    hub.add_account("anthropic", "A", &a).await;
    let r = hub
        .anthropic(chat("anthropic/claude-haiku-5-5", false))
        .await;
    assert_eq!(r.status(), 529);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "overloaded_error");
    let r = hub.openai(chat("anthropic/claude-haiku-5-5", false)).await;
    assert_eq!(r.status(), 529);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "overloaded_error");
    hub.handle.shutdown().await;
}

// ------------------------------------------------- Q7: JSON reply to a stream

#[tokio::test]
async fn json_reply_to_stream_request_is_restreamed() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("whole answer")))
        .mount(&a)
        .await;
    let id = hub.add_account("openai", "A", &a).await;
    let r = hub.anthropic(chat("openai/gpt-6-luna", true)).await;
    assert_eq!(r.status(), 200);
    assert!(r.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    let body = r.text().await.unwrap();
    let names: Vec<String> = sse_events(&body)
        .into_iter()
        .filter_map(|(e, _)| e)
        .collect();
    assert_eq!(names.first().map(String::as_str), Some("message_start"));
    assert_eq!(names.last().map(String::as_str), Some("message_stop"));
    assert!(body.contains("whole answer"));
    let h = hub.health(&id).await;
    assert_eq!(h["state"], "ok");
    assert_eq!(h["failures"], 0);
    let row = wait_log(&hub, |r| r["status"] == 200).await;
    assert_eq!(row["output_tokens"], 5);
    hub.handle.shutdown().await;
}

// ------------------------------------------------------------- L1..L3, S6

#[tokio::test]
async fn client_disconnect_before_commit_is_logged_as_499() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(openai_completion("late"))
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&a)
        .await;
    hub.add_account("openai", "A", &a).await;
    let r = hub
        .http
        .post(hub.url("/v1/chat/completions"))
        .bearer_auth(&hub.key)
        .timeout(Duration::from_millis(300))
        .json(&chat("openai/gpt-6-luna", false))
        .send()
        .await;
    assert!(r.is_err(), "client gave up");
    let row = wait_log(&hub, |r| r["status"] == 499).await;
    assert_eq!(row["error"], "client disconnected");
    assert_eq!(row["requested_model"], "openai/gpt-6-luna");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn missing_model_is_a_400_in_client_format() {
    let hub = hub().await;
    let r = hub
        .anthropic(json!({"max_tokens": 5, "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "invalid_request_error");
    assert!(v["error"]["message"].as_str().unwrap().contains("model"));
    let r = hub
        .openai(json!({"model": " ", "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 400);
    let r = hub
        .openai(json!({"model": "x".repeat(300), "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 400);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn oversized_body_is_413_in_client_format() {
    let hub = hub().await;
    let big = "a".repeat(33 * 1024 * 1024);
    let body =
        json!({"model": "x", "max_tokens": 5, "messages": [{"role": "user", "content": big}]});
    let r = hub.anthropic(body.clone()).await;
    assert_eq!(r.status(), 413);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["type"], "error");
    assert!(
        v["error"]["message"].as_str().unwrap().contains("32 MiB"),
        "{v}"
    );
    let r = hub.openai(body).await;
    assert_eq!(r.status(), 413);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "invalid_request_error");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn upstream_error_text_is_capped_and_redacted_in_logs() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let secret = "sk-ant-api03-SECRETSECRET1234567890";
    let text = format!("bad key {secret} {}", "x".repeat(3000));
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_json(json!({"error": {"message": text}})))
        .mount(&a)
        .await;
    let id = hub.add_account("openai", "A", &a).await;
    let r = hub.openai(chat("openai/gpt-6-luna", false)).await;
    assert_eq!(r.status(), 503);
    let row = wait_log(&hub, |r| r["status"] == 503).await;
    let err = row["error"].as_str().unwrap();
    let reason = row["route_reason"].as_str().unwrap();
    assert!(!err.contains(secret) && !reason.contains(secret));
    assert!(err.contains("[redacted]"), "{err}");
    assert!(err.chars().count() < 450, "{}", err.chars().count());
    let h = hub.health(&id).await;
    let last = h["last_error"].as_str().unwrap();
    assert!(!last.contains(secret), "{last}");
    hub.handle.shutdown().await;
}

// --------------------------------------------- S2: base_url bound to its key

#[tokio::test]
async fn changing_base_url_origin_requires_the_key_again() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let id = hub.add_account("openai", "A", &a).await;
    let p = format!("/api/accounts/{id}");
    let r = hub
        .send_json(Method::PATCH, &p, json!({"base_url": "http://127.0.0.1:9"}))
        .await;
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        v["error"],
        "re-enter the API key when changing the base URL"
    );
    // Same origin, other path: fine.
    let r = hub
        .send_json(
            Method::PATCH,
            &p,
            json!({"base_url": format!("{}/v1", a.uri())}),
        )
        .await;
    assert_eq!(r.status(), 200);
    // New origin with a new key: fine.
    let r = hub
        .send_json(
            Method::PATCH,
            &p,
            json!({"base_url": "http://127.0.0.1:9", "api_key": "sk-new"}),
        )
        .await;
    assert_eq!(r.status(), 200);
    // Clearing the override (back to the provider default) is an origin change too.
    let r = hub
        .send_json(Method::PATCH, &p, json!({"base_url": ""}))
        .await;
    assert_eq!(r.status(), 400);
    // Label-only changes need no key.
    let r = hub
        .send_json(Method::PATCH, &p, json!({"label": "renamed"}))
        .await;
    assert_eq!(r.status(), 200);
    hub.handle.shutdown().await;
}

// ------------------------------------------------------------ untested areas

#[tokio::test]
async fn invalid_upstream_bytes_fall_back_cleanly() {
    let hub = hub().await;
    let bad_json = MockServer::start().await;
    let bad_utf8 = MockServer::start().await;
    let bad_sse = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("{not json", "application/json"))
        .mount(&bad_json)
        .await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![0xff, 0xfe, 0x00, 0x80], "application/json"),
        )
        .mount(&bad_utf8)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            b"data: {broken\n\ndata: \xff\xfe\n\n".to_vec(),
            "text/event-stream",
        ))
        .mount(&bad_sse)
        .await;
    hub.add_account("openai", "J", &bad_json).await;
    hub.add_account("openai", "U", &bad_utf8).await;
    hub.add_account("openai", "S", &bad_sse).await;
    for stream in [false, true] {
        let r = hub.anthropic(chat("openai/gpt-6-luna", stream)).await;
        assert_eq!(r.status(), 503, "stream={stream}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["type"], "error");
        let msg = v["error"]["message"].as_str().unwrap();
        assert!(msg.contains("upstream attempt"), "{msg}");
    }
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn model_map_via_api_longest_pattern_wins() {
    let hub = hub().await;
    let oa = MockServer::start().await;
    let an = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("oa")))
        .mount(&oa)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("an")))
        .mount(&an)
        .await;
    hub.add_account("openai", "o", &oa).await;
    hub.add_account("anthropic", "a", &an).await;
    let mut s: Value = hub.get("/api/settings").await.json().await.unwrap();
    s["model_map"] = json!({
        "claude-*": "openai/gpt-6-luna",
        "claude-haiku-*": "anthropic/claude-haiku-5-5",
    });
    let r = hub.send_json(Method::PUT, "/api/settings", s).await;
    assert_eq!(r.status(), 200);
    let r = hub.anthropic(chat("claude-sonnet-4-5", false)).await;
    assert_eq!(r.headers()["x-9aihub-route"], "openai/gpt-6-luna");
    let r = hub.anthropic(chat("CLAUDE-HAIKU-4-5", false)).await;
    assert_eq!(r.headers()["x-9aihub-route"], "anthropic/claude-haiku-5-5");
    let row = wait_log(&hub, |r| r["requested_model"] == "CLAUDE-HAIKU-4-5").await;
    assert!(row["route_reason"]
        .as_str()
        .unwrap()
        .contains("model_map 'claude-haiku-*'"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn huge_tool_result_goes_through_the_server() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("done")))
        .mount(&a)
        .await;
    hub.add_account("anthropic", "A", &a).await;
    let mut out = String::new();
    for i in 0..300_000 {
        out.push_str(&format!("src/module_{i}/file.rs: ok ✓ 测试\n"));
    }
    assert!(out.len() > 10 * 1024 * 1024);
    let body = json!({"model": "anthropic/claude-haiku-5-5", "max_tokens": 10, "messages": [
        {"role": "user", "content": "run it"},
        {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls -R"}}]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": out}]}
    ]});
    let started = Instant::now();
    let r = hub.anthropic(body).await;
    assert_eq!(r.status(), 200);
    assert!(started.elapsed() < Duration::from_secs(60));
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["content"][0]["text"], "done");
    hub.handle.shutdown().await;
}

/// Restart the hub on the same data directory.
async fn restart(hub: Hub) -> Hub {
    let Hub {
        handle, dir, http, ..
    } = hub;
    handle.shutdown().await;
    let h = hub_server::start(hub_server::ServerOptions {
        paths: hub_store::Paths::under(dir.path()),
        host: Some("127.0.0.1".into()),
        port: Some(0),
    })
    .await
    .expect("restart");
    Hub {
        base: h.base_url(),
        key: h.api_key.clone(),
        admin: h.admin_token.clone(),
        handle: h,
        dir,
        http,
    }
}

fn spend_row(id: &str, ts_ms: i64, tier: &str, cost: f64) -> hub_store::RequestLog {
    hub_store::RequestLog {
        id: id.into(),
        ts_ms,
        client_format: "openai-chat".into(),
        requested_model: "hub/t".into(),
        provider: Some("openai".into()),
        model: Some("gpt-6-luna".into()),
        profile: Some("t".into()),
        tier: Some(tier.into()),
        status: 200,
        cost_usd: cost,
        ..Default::default()
    }
}

#[tokio::test]
async fn budgets_are_rebuilt_from_today_only_after_restart() {
    let hub = hub().await;
    let oa = MockServer::start().await;
    let an = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("paid")))
        .mount(&oa)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("backup")))
        .mount(&an)
        .await;
    hub.add_account("openai", "o", &oa).await;
    hub.add_account("anthropic", "a", &an).await;
    let r = hub
        .set_profiles(json!({
            "default_profile": "t",
            "profiles": [{"id": "t", "tiers": [
                {"name": "paid", "targets": ["openai/gpt-6-luna"], "daily_budget_usd": 1.0},
                {"name": "backup", "targets": ["anthropic/claude-haiku-5-5"]}
            ]}]
        }))
        .await;
    assert_eq!(r.status(), 200);
    let db = hub.dir.path().join("9aihub.db");
    let now = jiff::Timestamp::now().as_millisecond();
    // Yesterday's spend must not count after a restart.
    let store = hub_store::Store::open(&db).unwrap();
    store
        .insert_request(&spend_row(
            "r_old",
            now - 86_400_000 - 3_600_000,
            "paid",
            50.0,
        ))
        .unwrap();
    drop(store);
    let hub = restart(hub).await;
    let r = hub.openai(chat("hub/t", false)).await;
    assert_eq!(r.headers()["x-9aihub-route"], "openai/gpt-6-luna");

    // Today's spend recorded before the restart is restored: tier exhausted.
    let store = hub_store::Store::open(&db).unwrap();
    store
        .insert_request(&spend_row("r_today", now, "paid", 2.0))
        .unwrap();
    drop(store);
    let hub = restart(hub).await;
    let r = hub.openai(chat("hub/t", false)).await;
    assert_eq!(r.headers()["x-9aihub-route"], "anthropic/claude-haiku-5-5");
    hub.handle.shutdown().await;
}

// ------------------------------------------------------- Q3: TCP_NODELAY

/// Small SSE writes must not be held back by Nagle + delayed ACK: without
/// TCP_NODELAY on the accepted socket, the first body frame waits for the ACK
/// of the response head (~40 ms on Linux loopback; QA bench: 43.8 ms p50 per
/// stream vs 0.4 ms with NODELAY). Median of 7 fast streams must stay well below.
#[tokio::test]
async fn fast_streams_are_not_delayed_by_nagle() {
    let hub = hub().await;
    let mut steps = vec![Step::Send(
        openai_chunk(json!({"role": "assistant", "content": ""}), Value::Null).into_bytes(),
    )];
    for i in 0..5 {
        steps.push(Step::Send(openai_part(&format!("t{i} "))));
    }
    steps.push(Step::Send(
        openai_chunk(json!({}), json!("stop")).into_bytes(),
    ));
    steps.push(Step::Send(b"data: [DONE]\n\n".to_vec()));
    let up = scripted_upstream("text/event-stream", false, steps).await;
    hub.add_account_url("openai", "A", &up).await;
    let _ = hub
        .openai(chat("openai/gpt-6-luna", true))
        .await
        .text()
        .await;
    let mut times = Vec::new();
    for _ in 0..7 {
        let started = Instant::now();
        let body = hub
            .openai(chat("openai/gpt-6-luna", true))
            .await
            .text()
            .await
            .unwrap();
        times.push(started.elapsed());
        assert!(body.contains("t4"));
    }
    times.sort();
    let median = times[times.len() / 2];
    eprintln!("stream median {median:?}");
    assert!(median < Duration::from_millis(35), "{times:?}");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn running_hub_is_recognised_by_its_health_signature() {
    let hub = hub().await;
    assert!(hub_server::is_9aihub_at(&hub.base).await);
    let other = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "ok"})))
        .mount(&other)
        .await;
    assert!(!hub_server::is_9aihub_at(&other.uri()).await);
    assert!(!hub_server::is_9aihub_at("http://127.0.0.1:1").await);
    let cfg = hub_store::Config {
        host: "0.0.0.0".into(),
        port: 4242,
        ..Default::default()
    };
    assert_eq!(hub_server::local_base_url(&cfg), "http://127.0.0.1:4242");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn retention_change_via_api_prunes_old_logs() {
    let hub = hub().await;
    let db = hub.dir.path().join("9aihub.db");
    let now = jiff::Timestamp::now().as_millisecond();
    let store = hub_store::Store::open(&db).unwrap();
    store
        .insert_request(&spend_row("r_ancient", now - 20 * 86_400_000, "paid", 0.0))
        .unwrap();
    store
        .insert_request(&spend_row("r_recent", now - 86_400_000, "paid", 0.0))
        .unwrap();
    assert_eq!(hub.logs(2).await.len(), 2);
    let mut s: Value = hub.get("/api/settings").await.json().await.unwrap();
    s["retention_days"] = json!(7);
    assert_eq!(
        hub.send_json(Method::PUT, "/api/settings", s)
            .await
            .status(),
        200
    );
    let rows = hub.logs(1).await;
    let ids: Vec<&str> = rows.iter().filter_map(|r| r["id"].as_str()).collect();
    assert_eq!(ids, vec!["r_recent"]);
    hub.handle.shutdown().await;
}
