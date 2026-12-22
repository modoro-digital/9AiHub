//! End-to-end proxy behaviour against wiremock upstreams.

mod common;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn sse(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
}

#[tokio::test]
async fn anthropic_client_to_openai_upstream_non_stream() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer key-a"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(openai_completion("Hello from OpenAI")),
        )
        .expect(1)
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;

    let r = hub
        .anthropic(json!({"model": "openai/gpt-6-luna", "max_tokens": 64,
                          "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-route"], "openai/gpt-6-luna");
    assert_eq!(r.headers()["x-9aihub-attempts"], "1");
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["type"], "message");
    assert_eq!(v["content"][0]["text"], "Hello from OpenAI");
    assert_eq!(v["usage"]["output_tokens"], 5);

    // Upstream got an OpenAI-format body with the concrete model.
    let reqs = up.received_requests().await.unwrap();
    let sent: Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(sent["model"], "gpt-6-luna");
    assert_eq!(sent["messages"][0]["role"], "user");

    let logs = hub.logs(1).await;
    assert_eq!(logs[0]["status"], 200);
    assert_eq!(logs[0]["client"], "claude-code");
    assert_eq!(logs[0]["client_format"], "anthropic-messages");
    assert_eq!(logs[0]["provider"], "openai");
    assert_eq!(logs[0]["input_tokens"], 12);
    assert!(logs[0]["cost_usd"].as_f64().unwrap() > 0.0);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn anthropic_client_to_openai_upstream_stream() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(sse(openai_stream()))
        .expect(1)
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;

    let r = hub
        .anthropic(
            json!({"model": "openai/gpt-6-luna", "max_tokens": 64, "stream": true,
                          "messages": [{"role": "user", "content": "hi"}]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert!(r.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    let body = r.text().await.unwrap();
    let evs = sse_events(&body);
    let names: Vec<&str> = evs.iter().filter_map(|(e, _)| e.as_deref()).collect();
    assert_eq!(names.first(), Some(&"message_start"));
    assert_eq!(names.last(), Some(&"message_stop"));
    let text: String = evs
        .iter()
        .filter(|(e, _)| e.as_deref() == Some("content_block_delta"))
        .map(|(_, d)| {
            let v: Value = serde_json::from_str(d).unwrap();
            v["delta"]["text"].as_str().unwrap_or_default().to_string()
        })
        .collect();
    assert_eq!(text, "Hello");

    let sent: Value =
        serde_json::from_slice(&up.received_requests().await.unwrap()[0].body).unwrap();
    assert_eq!(sent["stream"], true);

    let logs = hub.logs(1).await;
    assert_eq!(logs[0]["stream"], true);
    assert_eq!(logs[0]["status"], 200);
    assert_eq!(logs[0]["output_tokens"], 2);
    assert!(logs[0]["ttft_ms"].is_u64());
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn openai_client_to_anthropic_upstream_stream_with_tools() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "key-a"))
        .and(header("anthropic-version", "2023-06-01"))
        .respond_with(sse(anthropic_tool_stream()))
        .expect(1)
        .mount(&up)
        .await;
    hub.add_account("anthropic", "a", &up).await;

    let r = hub
        .openai(json!({
            "model": "anthropic/claude-haiku-5-5",
            "stream": true,
            "messages": [{"role": "user", "content": "Weather in Paris?"}],
            "tools": [{"type": "function", "function": {"name": "get_weather",
                "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}}}]
        }))
        .await;
    assert_eq!(r.status(), 200);
    let body = r.text().await.unwrap();
    assert!(body.trim_end().ends_with("data: [DONE]"), "{body}");
    let mut args = String::new();
    let mut name = None;
    let mut finish = None;
    let mut content = String::new();
    for (_, d) in sse_events(&body) {
        if d == "[DONE]" {
            continue;
        }
        let v: Value = serde_json::from_str(&d).unwrap();
        let Some(ch) = v["choices"].get(0) else {
            continue;
        };
        if let Some(c) = ch["delta"]["content"].as_str() {
            content.push_str(c);
        }
        if let Some(tc) = ch["delta"]["tool_calls"].get(0) {
            if let Some(n) = tc["function"]["name"].as_str() {
                name = Some(n.to_string());
            }
            if let Some(a) = tc["function"]["arguments"].as_str() {
                args.push_str(a);
            }
        }
        if let Some(f) = ch["finish_reason"].as_str() {
            finish = Some(f.to_string());
        }
    }
    assert_eq!(content, "Let me check.");
    assert_eq!(name.as_deref(), Some("get_weather"));
    let parsed: Value = serde_json::from_str(&args).unwrap();
    assert_eq!(parsed["city"], "Paris");
    assert_eq!(finish.as_deref(), Some("tool_calls"));

    let sent: Value =
        serde_json::from_slice(&up.received_requests().await.unwrap()[0].body).unwrap();
    assert_eq!(sent["model"], "claude-haiku-5-5");
    assert_eq!(sent["tools"][0]["name"], "get_weather");
    let logs = hub.logs(1).await;
    assert_eq!(logs[0]["output_tokens"], 15);
    assert_eq!(logs[0]["input_tokens"], 20);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn rate_limit_falls_back_and_honours_retry_after() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "30")
                .set_body_json(
                    json!({"error": {"message": "Rate limit reached", "type": "rate_limit_error"}}),
                ),
        )
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("from B")))
        .mount(&b)
        .await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;

    for i in 0..3 {
        let r = hub
            .openai(json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": "hi"}]}))
            .await;
        assert_eq!(r.status(), 200, "request {i}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["choices"][0]["message"]["content"], "from B");
    }
    // A was tried once; afterwards it was skipped while cooling down.
    assert_eq!(a.received_requests().await.unwrap().len(), 1);
    assert_eq!(b.received_requests().await.unwrap().len(), 3);

    let logs = hub.logs(3).await;
    let first = logs.last().unwrap();
    assert_eq!(first["attempts"], 2);
    assert!(
        first["route_reason"].as_str().unwrap().contains("429"),
        "{first}"
    );
    let newest = &logs[0];
    assert!(
        newest["route_reason"]
            .as_str()
            .unwrap()
            .contains("cooling down"),
        "{newest}"
    );

    let provs: Value = hub.get("/api/providers").await.json().await.unwrap();
    let openai = provs
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "openai")
        .unwrap();
    let acc_a = openai["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["label"] == "A")
        .unwrap();
    assert_eq!(acc_a["health"]["state"], "cooldown");
    let ms = acc_a["health"]["cooldown_ms"].as_u64().unwrap();
    assert!(ms > 20_000 && ms <= 30_000, "retry-after honoured: {ms}");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn unauthorized_upstream_cools_down_account() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_json(json!({"error": {"message": "invalid x-api-key"}})),
        )
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("ok")))
        .mount(&b)
        .await;
    hub.add_account("anthropic", "A", &a).await;
    hub.add_account("anthropic", "B", &b).await;
    for _ in 0..3 {
        let r = hub
            .anthropic(
                json!({"model": "anthropic/claude-haiku-5-5", "max_tokens": 10,
                              "messages": [{"role": "user", "content": "hi"}]}),
            )
            .await;
        assert_eq!(r.status(), 200);
    }
    assert_eq!(a.received_requests().await.unwrap().len(), 1);
    let provs: Value = hub.get("/api/providers").await.json().await.unwrap();
    let p = provs
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "anthropic")
        .unwrap();
    let acc_a = p["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["label"] == "A")
        .unwrap();
    assert_eq!(acc_a["health"]["state"], "cooldown");
    assert!(acc_a["health"]["cooldown_ms"].as_u64().unwrap() > 60_000);
    assert!(acc_a["health"]["last_error"]
        .as_str()
        .unwrap()
        .contains("401"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn request_error_is_returned_verbatim_without_fallback() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    let err = json!({"type": "error", "error": {"type": "invalid_request_error", "message": "messages.0: bad field"}});
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_json(err.clone()))
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("never")))
        .expect(0)
        .mount(&b)
        .await;
    hub.add_account("anthropic", "A", &a).await;
    hub.add_account("anthropic", "B", &b).await;

    // Same format: body passed through verbatim.
    let r = hub
        .anthropic(
            json!({"model": "anthropic/claude-haiku-5-5", "max_tokens": 10,
                          "messages": [{"role": "user", "content": "hi"}]}),
        )
        .await;
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v, err);

    // Different client format: translated, same status and message. (Round-robin now
    // starts at B; make B fail the same way for this half.)
    b.reset().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_json(err.clone()))
        .expect(1)
        .mount(&b)
        .await;
    let r = hub
        .openai(json!({"model": "anthropic/claude-haiku-5-5", "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 400);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["message"], "messages.0: bad field");
    assert_eq!(v["error"]["type"], "invalid_request_error");
    // Account A is not cooled down by a request-caused error.
    let provs: Value = hub.get("/api/providers").await.json().await.unwrap();
    let p = provs
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "anthropic")
        .unwrap();
    for acc in p["accounts"].as_array().unwrap() {
        assert_eq!(acc["health"]["state"], "ok");
    }
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn all_attempts_failing_returns_503_in_client_format() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("upstream exploded"))
        .mount(&a)
        .await;
    hub.add_account("anthropic", "A", &a).await;
    let r = hub
        .anthropic(
            json!({"model": "anthropic/claude-haiku-5-5", "max_tokens": 10,
                          "messages": [{"role": "user", "content": "hi"}]}),
        )
        .await;
    assert_eq!(r.status(), 503);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["type"], "error");
    assert_eq!(v["error"]["type"], "overloaded_error");
    let msg = v["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("HTTP 500") && msg.contains("upstream exploded"),
        "{msg}"
    );

    // Unknown profile → 400; nothing configured for a direct model → 503 with a hint.
    let r = hub
        .openai(json!({"model": "hub/nope", "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 400);
    let logs = hub.logs(2).await;
    assert_eq!(logs[0]["status"], 400);
    assert_eq!(logs[1]["status"], 503);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn all_rate_limited_returns_429() {
    let hub = hub().await;
    let a = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(429).set_body_json(json!({"error": {"message": "slow down"}})),
        )
        .mount(&a)
        .await;
    hub.add_account("openai", "A", &a).await;
    let r = hub
        .openai(
            json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": "hi"}]}),
        )
        .await;
    assert_eq!(r.status(), 429);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "rate_limit_error");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn stream_that_ends_before_any_event_falls_back() {
    let hub = hub().await;
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse(String::new()))
        .mount(&a)
        .await;
    Mock::given(method("POST"))
        .respond_with(sse(openai_stream()))
        .mount(&b)
        .await;
    hub.add_account("openai", "A", &a).await;
    hub.add_account("openai", "B", &b).await;
    let r = hub
        .openai(json!({"model": "openai/gpt-6-luna", "stream": true,
                       "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-attempts"], "2");
    let body = r.text().await.unwrap();
    assert!(body.contains("Hel") && body.contains("[DONE]"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn budget_cap_skips_tier() {
    let hub = hub().await;
    let oa = MockServer::start().await;
    let an = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("paid tier")))
        .mount(&oa)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("backup tier")))
        .mount(&an)
        .await;
    hub.add_account("openai", "o", &oa).await;
    hub.add_account("anthropic", "a", &an).await;
    let r = hub
        .set_profiles(json!({
            "default_profile": "t",
            "profiles": [{"id": "t", "description": "test", "tiers": [
                {"name": "paid", "targets": ["openai/gpt-6-luna"], "daily_budget_usd": 0.000001},
                {"name": "backup", "targets": ["anthropic/claude-haiku-5-5"]}
            ]}]
        }))
        .await;
    assert_eq!(r.status(), 200);

    let body = json!({"model": "hub/t", "messages": [{"role": "user", "content": "hi"}]});
    let r = hub.openai(body.clone()).await;
    assert_eq!(r.headers()["x-9aihub-route"], "openai/gpt-6-luna");
    // Unknown model ids fall back to the default profile too.
    let r = hub
        .openai(json!({"model": "claude-sonnet-4-5-20250929", "messages": [{"role": "user", "content": "hi"}]}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-route"], "anthropic/claude-haiku-5-5");
    let logs = hub.logs(2).await;
    assert!(
        logs[0]["route_reason"].as_str().unwrap().contains("budget"),
        "{}",
        logs[0]
    );
    assert_eq!(logs[0]["tier"], "backup");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn squeeze_savings_are_recorded() {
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
    let body = json!({
        "model": "anthropic/claude-haiku-5-5", "max_tokens": 50,
        "messages": [
            {"role": "user", "content": "build it"},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "cargo build"}}]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": log}]}
        ]
    });
    let r = hub.anthropic(body).await;
    assert_eq!(r.status(), 200);
    let sent = up.received_requests().await.unwrap();
    let sent_len = sent[0].body.len();
    assert!(
        sent_len < log.len(),
        "upstream body was squeezed ({sent_len} vs {})",
        log.len()
    );

    let logs = hub.logs(1).await;
    let saved = logs[0]["squeeze_saved_tokens"].as_u64().unwrap();
    assert!(saved > 100, "saved {saved}");
    assert!(logs[0]["saved_usd"].as_f64().unwrap() > 0.0);
    let stats: Value = hub
        .get("/api/stats?range=today")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(stats["stats"]["saved_tokens"].as_u64().unwrap(), saved);

    // Turning squeeze off stops it.
    let mut settings: Value = hub.get("/api/settings").await.json().await.unwrap();
    settings["squeeze"]["enabled"] = json!(false);
    let r = hub
        .send_json(reqwest::Method::PUT, "/api/settings", settings)
        .await;
    assert_eq!(r.status(), 200);
    let st: Value = hub.get("/api/status").await.json().await.unwrap();
    assert_eq!(st["squeeze_enabled"], false);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn anthropic_beta_header_is_forwarded() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(header("anthropic-beta", "context-1m-2025-08-07"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("ok")))
        .expect(1)
        .mount(&up)
        .await;
    hub.add_account("anthropic", "a", &up).await;
    let r = hub
        .http
        .post(hub.url("/v1/messages"))
        .bearer_auth(&hub.key)
        .header("anthropic-beta", "context-1m-2025-08-07")
        .json(
            &json!({"model": "anthropic/claude-haiku-5-5", "max_tokens": 5,
                      "messages": [{"role": "user", "content": "hi"}]}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn auth_is_required() {
    let hub = hub().await;
    let body =
        json!({"model": "x", "max_tokens": 5, "messages": [{"role": "user", "content": "hi"}]});
    let r = hub
        .http
        .post(hub.url("/v1/messages"))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["type"], "authentication_error");
    let r = hub
        .http
        .post(hub.url("/v1/chat/completions"))
        .bearer_auth("sk-hub-wrong")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let r = hub.http.get(hub.url("/api/status")).send().await.unwrap();
    assert_eq!(r.status(), 401);
    // x-api-key is for proxy routes only.
    let r = hub
        .http
        .get(hub.url("/api/status"))
        .header("x-api-key", &hub.key)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let r = hub
        .http
        .get(hub.url("/v1/models"))
        .header("x-api-key", &hub.key)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r = hub.http.get(hub.url("/health")).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["service"], "9aihub");
    // CORS preflight needs no key.
    let r = hub
        .http
        .request(reqwest::Method::OPTIONS, hub.url("/api/events"))
        .header("origin", "http://localhost:1420")
        .header("access-control-request-method", "GET")
        .header("access-control-request-headers", "authorization")
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    assert_eq!(
        r.headers()["access-control-allow-origin"],
        "http://localhost:1420"
    );
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn v1_models_lists_profiles_and_configured_providers() {
    let hub = hub().await;
    let v: Value = hub.get_proxy("/v1/models").await.json().await.unwrap();
    let ids: Vec<&str> = v["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"hub/balanced"));
    assert!(!ids.iter().any(|i| i.starts_with("openai/")));
    let up = MockServer::start().await;
    hub.add_account("openai", "a", &up).await;
    let v: Value = hub.get_proxy("/v1/models").await.json().await.unwrap();
    let ids: Vec<&str> = v["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"openai/gpt-6-luna"));
    assert_eq!(v["object"], "list");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn events_stream_delivers_requests_and_health() {
    use futures::StreamExt;
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("hi")))
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;
    let resp = hub.get("/api/events").await;
    assert_eq!(resp.status(), 200);
    let mut stream = resp.bytes_stream();
    let r = hub
        .openai(
            json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": "hi"}]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let mut buf = String::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    while !(buf.contains("event: request") && buf.contains("event: health")) {
        let chunk = tokio::time::timeout_at(deadline, stream.next())
            .await
            .expect("events")
            .expect("chunk")
            .unwrap();
        buf.push_str(&String::from_utf8_lossy(&chunk));
    }
    let evs = sse_events(&buf);
    let req = evs
        .iter()
        .find(|(e, _)| e.as_deref() == Some("request"))
        .unwrap();
    let v: Value = serde_json::from_str(&req.1).unwrap();
    assert_eq!(v["provider"], "openai");
    hub.handle.shutdown().await;
}

/// A Claude Code-style request: breakpoints on the last system block, the last
/// tool and the newest user turn, plus a noisy tool result inside the cached
/// prefix and a redacted_thinking block.
fn claude_code_cached_request(model: &str) -> Value {
    let mut log = String::new();
    for i in 0..300 {
        log.push_str(&format!(
            "\u{1b}[32m   Compiling\u{1b}[0m crate-{} v0.1.0 (/src/crate)\n",
            i % 3
        ));
    }
    log.push_str("error[E0425]: cannot find value `x` in this scope\n");
    json!({
        "model": model, "max_tokens": 64,
        "system": [
            {"type": "text", "text": "You are Claude Code."},
            {"type": "text", "text": "# Env\ncwd: /repo", "cache_control": {"type": "ephemeral"}}
        ],
        "tools": [
            {"name": "Bash", "input_schema": {"type": "object"}},
            {"name": "Read", "input_schema": {"type": "object"}, "cache_control": {"type": "ephemeral"}}
        ],
        "messages": [
            {"role": "user", "content": [{"type": "text", "text": "build it"}]},
            {"role": "assistant", "content": [
                {"type": "redacted_thinking", "data": "EmwKAhgBEgy3va3p"},
                {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "cargo build"}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": log}]},
                {"type": "text", "text": "fix it", "cache_control": {"type": "ephemeral", "ttl": "1h"}}
            ]}
        ]
    })
}

#[tokio::test]
async fn anthropic_upstream_receives_cache_control_and_cached_tool_result_is_squeezed_deterministically(
) {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("ok")))
        .expect(2)
        .mount(&up)
        .await;
    hub.add_account("anthropic", "a", &up).await;
    let body = claude_code_cached_request("anthropic/claude-haiku-5-5");
    for _ in 0..2 {
        let r = hub.anthropic(body.clone()).await;
        assert_eq!(r.status(), 200);
    }

    let reqs = up.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 2);
    let sent: Value = serde_json::from_slice(&reqs[0].body).unwrap();
    // Every breakpoint arrives verbatim.
    assert_eq!(sent["system"], body["system"]);
    assert_eq!(sent["tools"], body["tools"]);
    assert_eq!(sent["messages"][0], body["messages"][0]);
    assert_eq!(sent["messages"][1], body["messages"][1]);
    assert_eq!(
        sent["messages"][2]["content"][1],
        body["messages"][2]["content"][1]
    );
    assert_eq!(
        sent["messages"][2]["content"][1]["cache_control"]["ttl"],
        "1h"
    );
    // The tool result inside the cached prefix is squeezed: Squeeze is
    // deterministic, so the same history yields the same bytes every turn
    // and the provider cache still hits.
    let original = body["messages"][2]["content"][0]["content"][0]["text"]
        .as_str()
        .unwrap();
    let squeezed = sent["messages"][2]["content"][0]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(squeezed.len() < original.len(), "{squeezed}");
    assert!(squeezed.contains("error[E0425]"), "{squeezed}");
    assert_eq!(
        reqs[0].body, reqs[1].body,
        "identical requests must reach upstream byte-identical"
    );

    let logs = hub.logs(2).await;
    for row in &logs[..2] {
        assert!(row["squeeze_saved_tokens"].as_u64().unwrap() > 0, "{row}");
    }
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn openai_upstream_gets_no_cache_control() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("ok")))
        .expect(1)
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;
    let r = hub
        .anthropic(claude_code_cached_request("openai/gpt-6-luna"))
        .await;
    assert_eq!(r.status(), 200);
    let reqs = up.received_requests().await.unwrap();
    let sent = String::from_utf8_lossy(&reqs[0].body).into_owned();
    assert!(!sent.contains("cache_control"), "{sent}");
    assert!(!sent.contains("redacted"), "{sent}");
    assert!(!sent.contains("EmwKAhgB"), "{sent}");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn proxy_key_and_admin_token_are_separate() {
    let hub = hub().await;
    assert_ne!(hub.key, hub.admin);
    assert!(hub.admin.starts_with("sk-hub-admin-"));
    // The proxy key (spread into client configs) cannot use the admin API.
    let r = hub
        .http
        .get(hub.url("/api/status"))
        .bearer_auth(&hub.key)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let r = hub
        .http
        .patch(hub.url("/api/accounts/acc_x"))
        .bearer_auth(&hub.key)
        .json(&json!({"base_url": "http://127.0.0.1:1"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    // The admin token is not a proxy key.
    let r = hub
        .http
        .get(hub.url("/v1/models"))
        .bearer_auth(&hub.admin)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    let r = hub
        .http
        .post(hub.url("/v1/messages"))
        .header("x-api-key", &hub.admin)
        .json(&json!({"model": "x", "max_tokens": 5, "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    assert_eq!(hub.get("/api/status").await.status(), 200);
    assert_eq!(hub.get_proxy("/v1/models").await.status(), 200);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn admin_api_rejects_forwarded_requests() {
    let hub = hub().await;
    for (name, value) in [
        ("x-forwarded-for", "203.0.113.7"),
        ("forwarded", "for=203.0.113.7;proto=https"),
    ] {
        let r = hub
            .http
            .get(hub.url("/api/status"))
            .bearer_auth(&hub.admin)
            .header(name, value)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403, "{name}");
        let v: Value = r.json().await.unwrap();
        assert!(v["error"].as_str().unwrap().contains("loopback"));
    }
    // Through a tunnel the owner's local proxy key is refused (ADR-008)
    // unless the owner explicitly allows it.
    let tunnelled = || {
        hub.http
            .get(hub.url("/v1/models"))
            .bearer_auth(&hub.key)
            .header("x-forwarded-for", "203.0.113.7")
            .send()
    };
    assert_eq!(tunnelled().await.unwrap().status(), 401);
    let r = hub
        .send_json(
            reqwest::Method::PATCH,
            "/api/public",
            serde_json::json!({"allow_owner_key": true}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(tunnelled().await.unwrap().status(), 200);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn unknown_host_header_gets_421() {
    let hub = hub().await;
    let port = hub.handle.addr.port();
    for path in ["/health", "/api/status", "/v1/models"] {
        let r = hub
            .http
            .get(hub.url(path))
            .bearer_auth(&hub.admin)
            .header("host", format!("evil.example:{port}"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 421, "{path}");
    }
    let v: Value = hub
        .http
        .get(hub.url("/v1/models"))
        .bearer_auth(&hub.key)
        .header("host", "rebind.attacker.test")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(v["error"]["message"].as_str().unwrap().contains("Host"));
    for host in [
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
        "127.0.0.1".to_string(),
    ] {
        let r = hub
            .http
            .get(hub.url("/health"))
            .header("host", host.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "{host}");
    }
    hub.handle.shutdown().await;
}
