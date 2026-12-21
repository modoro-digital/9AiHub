//! Usage analytics endpoints: `/api/stats`, `/api/usage/breakdown`,
//! `/api/topology` and the `flow` SSE event.

mod common;

use std::time::Duration;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn haiku() -> Value {
    json!({"model": "anthropic/claude-haiku-5-5", "max_tokens": 5,
           "messages": [{"role": "user", "content": "hi"}]})
}

async fn json_of(hub: &Hub, path: &str) -> Value {
    let r = hub.get(path).await;
    assert_eq!(r.status(), 200, "{path}");
    r.json().await.unwrap()
}

#[tokio::test]
async fn stats_ranges_insights_breakdown_and_topology() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("ok")))
        .mount(&up)
        .await;
    hub.add_account("anthropic", "a", &up).await;
    for _ in 0..6 {
        assert_eq!(hub.anthropic(haiku()).await.status(), 200);
    }
    // One failed request (upstream 400) from an unknown client.
    let bad = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(
                json!({"error": {"message": "bad", "type": "invalid_request_error"}}),
            ),
        )
        .mount(&bad)
        .await;
    hub.add_account("openai", "o", &bad).await;
    let r = hub
        .openai(
            json!({"model": "openai/gpt-6.2-sol", "messages": [{"role": "user", "content": "x"}]}),
        )
        .await;
    let status = r.status();
    let logs = hub.logs(7).await;
    assert!(
        status.is_client_error() || status.is_server_error(),
        "{status} {:?}",
        logs[0]
    );

    for (range, bucket) in [
        ("today", "hour"),
        ("24h", "hour"),
        ("7d", "day"),
        ("30d", "day"),
        ("90d", "day"),
        ("all", "day"),
    ] {
        let v = json_of(&hub, &format!("/api/stats?range={range}")).await;
        assert_eq!(v["range"], range);
        assert_eq!(v["bucket"], bucket, "{range}");
        let s = &v["stats"];
        assert_eq!(s["requests"], 7, "{range}");
        assert_eq!(s["errors"], 1);
        assert!(s["by_provider"].is_array());
        for k in [
            "cached_tokens",
            "cache_read_tokens",
            "cache_write_tokens",
            "p50_latency_ms",
            "p95_latency_ms",
            "fallbacks",
        ] {
            assert!(s[k].is_u64(), "{range}: {k}");
        }
        assert!((s["error_rate"].as_f64().unwrap() - 1.0 / 7.0).abs() < 1e-9);
        assert!(s["fallback_rate"].is_f64());
        let timeline = v["timeline"].as_array().unwrap();
        assert!(!timeline.is_empty());
        let total: u64 = timeline
            .iter()
            .map(|p| p["requests"].as_u64().unwrap())
            .sum();
        assert_eq!(total, 7, "{range} timeline");
        assert!(timeline
            .windows(2)
            .all(|w| w[0]["ts_ms"].as_i64() < w[1]["ts_ms"].as_i64()));
        let ins = &v["insights"];
        assert_eq!(ins["most_used_provider"]["key"], "anthropic");
        assert_eq!(ins["most_used_provider"]["requests"], 6);
        assert_eq!(ins["fastest_provider"]["key"], "anthropic");
        assert!(ins["fastest_provider"]["p50_ms"].is_u64());
        assert_eq!(ins["most_used_model"]["provider"], "anthropic");
        assert_eq!(ins["most_used_client"]["key"], "claude-code");
    }
    let v = json_of(&hub, "/api/stats?range=24h").await;
    assert_eq!(v["timeline"].as_array().unwrap().len(), 24);
    assert_eq!(v["series"].as_array().unwrap().len(), 2);
    let v = json_of(&hub, "/api/stats?range=90d").await;
    assert_eq!(v["timeline"].as_array().unwrap().len(), 90);
    assert_eq!(hub.get("/api/stats?range=1y").await.status(), 400);

    let v = json_of(&hub, "/api/usage/breakdown?range=7d&by=provider").await;
    assert_eq!(v["by"], "provider");
    let rows = v["rows"].as_array().unwrap();
    assert_eq!(rows[0]["key"], "anthropic");
    assert_eq!(rows[0]["requests"], 6);
    assert!(rows[0]["p50_ms"].is_u64());
    for k in [
        "input",
        "output",
        "cached",
        "cost_usd",
        "saved_tokens",
        "errors",
    ] {
        assert!(!rows[0][k].is_null(), "{k}");
    }
    assert_eq!(rows[1]["key"], "openai");
    assert_eq!(rows[1]["errors"], 1);
    assert!(rows[1]["p50_ms"].is_null());
    let v = json_of(&hub, "/api/usage/breakdown?range=all&by=model").await;
    assert_eq!(v["rows"][0]["provider"], "anthropic");
    let v = json_of(&hub, "/api/usage/breakdown?range=today&by=client").await;
    let keys: Vec<&str> = v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, vec!["claude-code", "unknown"]);
    let v = json_of(&hub, "/api/usage/breakdown?range=30d&by=profile").await;
    assert_eq!(v["rows"][0]["key"], "direct");
    assert_eq!(hub.get("/api/usage/breakdown?by=tier").await.status(), 400);
    assert_eq!(hub.get("/api/usage/breakdown?range=2d").await.status(), 400);

    let v = json_of(&hub, "/api/topology").await;
    assert_eq!(v["window"], "15m");
    assert_eq!(v["window_s"], 900);
    let ids: Vec<&str> = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec![
            "client:claude-code",
            "client:unknown",
            "hub",
            "provider:anthropic",
            "provider:openai"
        ]
    );
    let prov = &v["nodes"][3];
    assert_eq!(prov["kind"], "provider");
    assert_eq!(prov["requests"], 6);
    assert_eq!(prov["models"][0]["model"], "claude-haiku-5-5");
    let edges = v["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 4);
    assert_eq!(edges[2]["source"], "hub");
    assert_eq!(edges[2]["target"], "provider:anthropic");
    assert!(edges[2]["last_seen_ms"].as_i64().unwrap() > 0);
    assert_eq!(edges[1]["errors"], 1);
    assert_eq!(
        json_of(&hub, "/api/topology?window=2h").await["window_s"],
        7200
    );
    assert_eq!(hub.get("/api/topology?window=2d").await.status(), 400);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn events_stream_emits_flow_after_request() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("ok")))
        .mount(&up)
        .await;
    hub.add_account("anthropic", "a", &up).await;
    let mut es = hub.get("/api/events").await;
    assert_eq!(es.status(), 200);
    assert_eq!(hub.anthropic(haiku()).await.status(), 200);

    let mut buf = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !buf.contains("event: flow") {
        let chunk = tokio::time::timeout_at(deadline, es.chunk())
            .await
            .expect("flow event within 5s")
            .unwrap()
            .expect("stream open");
        buf.push_str(&String::from_utf8_lossy(&chunk));
    }
    // Read the rest of the flow frame.
    while !buf[buf.find("event: flow").unwrap()..].contains("\n\n") {
        let chunk = tokio::time::timeout_at(deadline, es.chunk())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        buf.push_str(&String::from_utf8_lossy(&chunk));
    }
    let events = sse_events(&buf);
    let names: Vec<_> = events.iter().filter_map(|(e, _)| e.as_deref()).collect();
    let req = names
        .iter()
        .position(|e| *e == "request")
        .expect("request event");
    let flow = names.iter().position(|e| *e == "flow").unwrap();
    assert!(req < flow, "request comes before flow: {names:?}");
    let data = &events
        .iter()
        .find(|(e, _)| e.as_deref() == Some("flow"))
        .unwrap()
        .1;
    let f: Value = serde_json::from_str(data).unwrap();
    assert_eq!(f["client"], "claude-code");
    assert_eq!(f["provider"], "anthropic");
    assert_eq!(f["model"], "claude-haiku-5-5");
    assert_eq!(f["status"], 200);
    assert_eq!(f["ok"], true);
    assert_eq!(f["fallback"], false);
    assert!(f["id"].is_string());
    hub.handle.shutdown().await;
}
