//! ADR-017: decision router end to end, against wiremock only (no real or paid calls).

mod common;

use std::time::{Duration, Instant};

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Upstream chat mocks: `strong` (openai, hard) and `cheap` (deepseek, easy).
struct Setup {
    hub: Hub,
    strong: MockServer,
    cheap: MockServer,
    decider: MockServer,
}

async fn upstream(text: &str) -> MockServer {
    let m = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion(text)))
        .mount(&m)
        .await;
    m
}

/// A System One answer (shape from https://docs.typesafe.ai/api).
fn s1_answer(choice: &str, confidence: f64) -> Value {
    json!({
        "model": "jev-1.14.0",
        "answers": {"difficulty": {"type": "choice", "choice": choice, "confidence": confidence,
                    "probabilities": {"easy": confidence, "hard": 1.0 - confidence}}},
        "usage": {"input_tokens": 1000, "output_tokens": 0}
    })
}

async fn decider(resp: ResponseTemplate) -> MockServer {
    let m = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/systemone"))
        .respond_with(resp)
        .mount(&m)
        .await;
    m
}

async fn setup(decider_resp: ResponseTemplate, decision: Value) -> Setup {
    let hub = hub().await;
    let strong = upstream("from strong").await;
    let cheap = upstream("from cheap").await;
    hub.add_account("openai", "strong-account", &strong).await;
    hub.add_account("deepseek", "cheap-account", &cheap).await;
    let r = hub
        .post(
            "/api/combos",
            json!({
                "name": "auto",
                "strategy": "decision",
                "targets": [
                    {"target": "openai/gpt-6.2-sol", "class": "hard"},
                    {"target": "deepseek/deepseek-flash", "class": "easy"}
                ]
            }),
        )
        .await;
    assert!(
        r.status().is_success(),
        "combo: {}",
        r.text().await.unwrap()
    );
    let d = decider(decider_resp).await;
    let mut cfg = json!({
        "enabled": true,
        "provider": "jev",
        "base_url": d.uri(),
        "timeout_ms": 800,
    });
    for (k, v) in decision.as_object().unwrap() {
        cfg[k] = v.clone();
    }
    let r = hub
        .send_json(reqwest::Method::PUT, "/api/decision", cfg)
        .await;
    assert_eq!(r.status(), 200, "decision cfg: {}", r.text().await.unwrap());
    let r = hub
        .send_json(
            reqwest::Method::PUT,
            "/api/decision/key",
            json!({"key": "jev-test-key-0123456789"}),
        )
        .await;
    assert_eq!(r.status(), 200);
    Setup {
        hub,
        strong,
        cheap,
        decider: d,
    }
}

async fn ask(s: &Setup, content: &str, headers: &[(&str, &str)]) -> (String, Value) {
    let mut rb = s
        .hub
        .http
        .post(s.hub.url("/v1/chat/completions"))
        .bearer_auth(&s.hub.key);
    for (k, v) in headers {
        rb = rb.header(*k, *v);
    }
    let r = rb
        .json(&json!({"model": "auto", "messages": [{"role": "user", "content": content}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    let text = v["choices"][0]["message"]["content"]
        .as_str()
        .unwrap()
        .to_string();
    (text, v)
}

async fn hits(m: &MockServer) -> Vec<wiremock::Request> {
    m.received_requests().await.unwrap()
}

/// Proxied rows (not decision rows), newest first.
async fn routed(hub: &Hub, n: usize) -> Vec<Value> {
    for _ in 0..50 {
        let rows: Vec<Value> = hub
            .logs(1)
            .await
            .into_iter()
            .filter(|r| r["client_format"] != "decision")
            .collect();
        if rows.len() >= n {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("expected {n} routed rows");
}

async fn decision_rows(hub: &Hub, n: usize) -> Vec<Value> {
    for _ in 0..50 {
        let rows: Vec<Value> = hub
            .logs(1)
            .await
            .into_iter()
            .filter(|r| r["client_format"] == "decision")
            .collect();
        if rows.len() >= n {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("expected {n} decision rows");
}

#[tokio::test]
async fn easy_task_goes_to_cheap_target_and_cost_is_recorded() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.93)),
        json!({}),
    )
    .await;
    let (text, _) = ask(&s, "rename x to count", &[]).await;
    assert_eq!(text, "from cheap");
    assert!(hits(&s.strong).await.is_empty());

    // The decider got the System One shape, the bearer key and only the summary.
    let calls = hits(&s.decider).await;
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].headers["authorization"],
        "Bearer jev-test-key-0123456789"
    );
    let body: Value = serde_json::from_slice(&calls[0].body).unwrap();
    assert_eq!(body["model"], "jev-latest");
    assert_eq!(body["questions"]["difficulty"]["type"], "choice");
    assert!(body["questions"]["difficulty"]["criteria"]["easy"].is_string());
    let state = body["state"].as_str().unwrap();
    assert!(state.contains("rename x to count"), "{state}");

    let row = &routed(&s.hub, 1).await[0];
    let reason = row["route_reason"].as_str().unwrap();
    assert!(
        reason.starts_with("decision: easy (confidence 0.93, jev-1.14.0, "),
        "{reason}"
    );
    assert!(
        reason.contains("combo 'auto' (decision); auto/easy #1"),
        "{reason}"
    );
    assert_eq!(row["tier"], "easy");
    assert!(!reason.contains("rename x"), "no prompt text in the reason");

    let d = &decision_rows(&s.hub, 1).await[0];
    assert_eq!(d["provider"], "typesafe");
    assert_eq!(d["model"], "jev-1.14.0");
    assert_eq!(d["input_tokens"], 1000);
    let cost = d["cost_usd"].as_f64().unwrap();
    assert!((cost - 1000.0 * 0.042 / 1e6).abs() < 1e-12, "{cost}");
    let dr = d["route_reason"].as_str().unwrap();
    assert!(dr.starts_with("decision for request "), "{dr}");
    assert!(!dr.contains("rename x"));

    let doc: Value = s.hub.get("/api/decision").await.json().await.unwrap();
    assert_eq!(doc["stats"]["calls"], 1);
    assert_eq!(doc["stats"]["easy"], 1);
    assert_eq!(doc["has_key"], true);
    assert!(doc["config"].get("api_key").is_none());
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn hard_task_goes_to_strong_target() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("hard", 0.75)),
        json!({}),
    )
    .await;
    let (text, _) = ask(&s, "redesign the storage layer", &[]).await;
    assert_eq!(text, "from strong");
    assert!(hits(&s.cheap).await.is_empty());
    let row = &routed(&s.hub, 1).await[0];
    assert_eq!(row["tier"], "hard");
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn low_confidence_keeps_strong_target() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.55)),
        json!({"min_confidence": 0.7}),
    )
    .await;
    let (text, _) = ask(&s, "maybe easy", &[]).await;
    assert_eq!(text, "from strong");
    let reason = routed(&s.hub, 1).await[0]["route_reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        reason.starts_with("decision: easy at confidence 0.55 < 0.70, hard targets first"),
        "{reason}"
    );
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn timeout_falls_back_to_strong_target_quickly() {
    let s = setup(
        ResponseTemplate::new(200)
            .set_body_json(s1_answer("easy", 0.99))
            .set_delay(Duration::from_secs(3)),
        json!({"timeout_ms": 150}),
    )
    .await;
    let t = Instant::now();
    let (text, _) = ask(&s, "anything", &[]).await;
    assert_eq!(text, "from strong");
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    let reason = routed(&s.hub, 1).await[0]["route_reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        reason.starts_with("decision: failed (timeout after 150 ms); hard targets first"),
        "{reason}"
    );
    let d = &decision_rows(&s.hub, 1).await[0];
    assert_eq!(d["status"], 502);
    assert_eq!(d["cost_usd"], 0.0);
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn decider_error_falls_back_without_leaking_the_body() {
    let s = setup(
        ResponseTemplate::new(422).set_body_json(json!({"detail": [{"loc": ["state"],
            "msg": "bad", "input": "SECRET-ECHO"}]})),
        json!({}),
    )
    .await;
    let (text, _) = ask(&s, "anything", &[]).await;
    assert_eq!(text, "from strong");
    let reason = routed(&s.hub, 1).await[0]["route_reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        reason.starts_with("decision: failed (HTTP 422)"),
        "{reason}"
    );
    let d = &decision_rows(&s.hub, 1).await[0];
    assert!(!d.to_string().contains("SECRET-ECHO"));
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn shield_masks_secrets_before_the_hosted_call() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.9)),
        json!({}),
    )
    .await;
    // The OpenAI account key the hub stores for "strong-account" (see add_account).
    let secret = "key-strong-account";
    ask(&s, &format!("why does {secret} not work?"), &[]).await;
    let calls = hits(&s.decider).await;
    let body = String::from_utf8_lossy(&calls[0].body).to_string();
    assert!(!body.contains(secret), "{body}");
    assert!(body.contains("[REDACTED:"), "{body}");
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn shield_opt_out_is_never_sent_to_a_hosted_decider() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.9)),
        json!({}),
    )
    .await;
    let (text, _) = ask(&s, "anything", &[("x-9aihub-shield", "off")]).await;
    assert_eq!(text, "from strong");
    assert!(hits(&s.decider).await.is_empty());
    let reason = routed(&s.hub, 1).await[0]["route_reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        reason.starts_with("decision: skipped (x-9aihub-shield: off"),
        "{reason}"
    );
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn decides_once_per_session_and_keeps_the_pin() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.9)),
        json!({}),
    )
    .await;
    let sess = [("x-claude-code-session-id", "sess-1")];
    assert_eq!(ask(&s, "first turn", &sess).await.0, "from cheap");
    assert_eq!(ask(&s, "second turn", &sess).await.0, "from cheap");
    assert_eq!(ask(&s, "third turn", &sess).await.0, "from cheap");
    assert_eq!(hits(&s.decider).await.len(), 1, "one call per session");
    let rows = routed(&s.hub, 3).await;
    let latest = rows[0]["route_reason"].as_str().unwrap();
    assert!(latest.starts_with("sticky:"), "{latest}");
    assert!(
        latest.contains("decision: easy (this session's first-turn decision)"),
        "{latest}"
    );
    // A new session asks again.
    ask(
        &s,
        "other session",
        &[("x-claude-code-session-id", "sess-2")],
    )
    .await;
    assert_eq!(hits(&s.decider).await.len(), 2);
    let doc: Value = s.hub.get("/api/decision").await.json().await.unwrap();
    assert_eq!(doc["stats"]["reused"], 2);
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn disabled_decider_routes_hard_first_without_calling() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.9)),
        json!({"enabled": false}),
    )
    .await;
    assert_eq!(ask(&s, "anything", &[]).await.0, "from strong");
    assert!(hits(&s.decider).await.is_empty());
    let reason = routed(&s.hub, 1).await[0]["route_reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(reason.starts_with("decision: off"), "{reason}");
    // Other models are untouched by the decider.
    let r = s
        .hub
        .openai(
            json!({"model": "openai/gpt-6.2-sol", "messages": [{"role": "user", "content": "x"}]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn ollaya_preset_sends_no_key_and_costs_nothing() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(json!({
            "model": "laya:en",
            "answers": {"difficulty": {"type": "choice", "choice": "easy", "confidence": 0.88}},
            "usage": {"input_tokens": 90, "output_tokens": 0}
        })),
        json!({"provider": "ollaya"}),
    )
    .await;
    // No key for Ollaya: drop the stored one.
    let r = s
        .hub
        .send_json(reqwest::Method::DELETE, "/api/decision/key", json!({}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(ask(&s, "small fix", &[]).await.0, "from cheap");
    let calls = hits(&s.decider).await;
    assert!(calls[0].headers.get("authorization").is_none());
    let body: Value = serde_json::from_slice(&calls[0].body).unwrap();
    assert_eq!(body["model"], "laya");
    let d = &decision_rows(&s.hub, 1).await[0];
    assert_eq!(d["provider"], "ollaya");
    assert_eq!(d["cost_usd"], 0.0);
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn openai_chat_adapter_works_with_any_local_model() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("hard", 0.9)),
        json!({}),
    )
    .await;
    let chat = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "qwen3.5",
            "choices": [{"message": {"role": "assistant",
                "content": "{\"difficulty\":\"easy\",\"confidence\":0.84}"}}],
            "usage": {"prompt_tokens": 150, "completion_tokens": 9}
        })))
        .mount(&chat)
        .await;
    let r = s
        .hub
        .send_json(
            reqwest::Method::PUT,
            "/api/decision",
            json!({"enabled": true, "provider": "openai-chat", "base_url": chat.uri(),
                   "input_per_mtok": 1.0, "output_per_mtok": 2.0}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(ask(&s, "small fix", &[]).await.0, "from cheap");
    assert!(hits(&s.decider).await.is_empty());
    let body: Value = serde_json::from_slice(&hits(&chat).await[0].body).unwrap();
    assert_eq!(body["model"], "qwen3.5");
    assert_eq!(body["messages"][1]["role"], "user");
    let d = &decision_rows(&s.hub, 1).await[0];
    assert_eq!(d["provider"], "openai-chat");
    let cost = d["cost_usd"].as_f64().unwrap();
    assert!((cost - (150.0 + 18.0) / 1e6).abs() < 1e-12, "{cost}");
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn test_endpoint_and_config_validation() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.95)),
        json!({"enabled": false}),
    )
    .await;
    // Works before the feature is enabled, with the sample prompt.
    let v: Value = s
        .hub
        .post("/api/decision/test", json!({}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["class"], "easy");
    assert!(v["note"].as_str().unwrap().starts_with("decision: easy"));
    let body: Value = serde_json::from_slice(&hits(&s.decider).await[0].body).unwrap();
    assert!(body["state"]
        .as_str()
        .unwrap()
        .contains("Rename the variable"));
    // Unsaved draft settings can be tested too.
    let v: Value = s
        .hub
        .post(
            "/api/decision/test",
            json!({"prompt": "x", "config": {"provider": "jev", "base_url": s.decider.uri(),
                   "min_confidence": 0.99}}),
        )
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(v["class"], "hard", "{v}");

    for bad in [
        json!({"timeout_ms": 1}),
        json!({"min_confidence": 2}),
        json!({"base_url": "file:///etc"}),
        json!({"provider": "nope"}),
    ] {
        let r = s
            .hub
            .send_json(reqwest::Method::PUT, "/api/decision", bad.clone())
            .await;
        assert!(r.status().is_client_error(), "{bad}");
    }
    // A decision combo needs both classes.
    let r = s
        .hub
        .post(
            "/api/combos",
            json!({"name": "half", "strategy": "decision",
                   "targets": [{"target": "openai/gpt-6.2-sol", "class": "hard"}]}),
        )
        .await;
    assert_eq!(r.status(), 400);
    s.hub.handle.shutdown().await;
}

#[tokio::test]
async fn jev_without_a_key_falls_back_without_calling() {
    let s = setup(
        ResponseTemplate::new(200).set_body_json(s1_answer("easy", 0.95)),
        json!({}),
    )
    .await;
    s.hub
        .send_json(reqwest::Method::DELETE, "/api/decision/key", json!({}))
        .await;
    assert_eq!(ask(&s, "x", &[]).await.0, "from strong");
    assert!(hits(&s.decider).await.is_empty());
    let reason = routed(&s.hub, 1).await[0]["route_reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        reason.starts_with("decision: failed (no API key"),
        "{reason}"
    );
    s.hub.handle.shutdown().await;
}
