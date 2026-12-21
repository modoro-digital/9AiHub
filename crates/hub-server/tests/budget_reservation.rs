//! Concurrent requests cannot overshoot a tier's daily budget by more than about one
//! request: each attempt reserves its estimated cost before dispatch.

mod common;

use std::time::Duration;

use common::*;
use serde_json::json;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn parallel_requests_overshoot_tier_budget_by_at_most_one_request() {
    const N: usize = 20;
    let hub = hub().await;
    // gpt-6-luna: $0.10/M in, $0.50/M out. Each call: 200k in + 1k out = $0.0205.
    let paid = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(300))
                .set_body_json(json!({
                    "id": "c", "object": "chat.completion", "created": 1, "model": "gpt-6-luna",
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": "paid"},
                                 "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 200_000, "completion_tokens": 1000,
                              "total_tokens": 201_000}
                })),
        )
        .mount(&paid)
        .await;
    let backup = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("backup")))
        .mount(&backup)
        .await;
    hub.add_account("openai", "o", &paid).await;
    hub.add_account("anthropic", "a", &backup).await;
    let budget = 0.1;
    let r = hub
        .set_profiles(json!({
            "default_profile": "t",
            "profiles": [{"id": "t", "tiers": [
                {"name": "paid", "targets": ["openai/gpt-6-luna"], "daily_budget_usd": budget},
                {"name": "backup", "targets": ["anthropic/claude-haiku-5-5"]}
            ]}]
        }))
        .await;
    assert_eq!(r.status(), 200);
    let per_request = (200_000.0 * 0.10 + 1000.0 * 0.50) / 1e6;
    // ~200k input tokens by the hub's chars/4 estimate; max_tokens = actual output.
    let prompt = "word ".repeat(160_000);
    let body = json!({"model": "hub/t", "max_tokens": 1000,
                      "messages": [{"role": "user", "content": prompt}]});
    let reqs = (0..N).map(|_| hub.openai(body.clone()));
    let resps = futures::future::join_all(reqs).await;
    let mut routes = Vec::new();
    for r in resps {
        assert_eq!(r.status(), 200);
        routes.push(r.headers()["x-9aihub-route"].to_str().unwrap().to_string());
    }
    let paid_n = routes
        .iter()
        .filter(|r| r.as_str() == "openai/gpt-6-luna")
        .count();
    let logs = hub.logs(N).await;
    let spent: f64 = logs
        .iter()
        .filter(|l| l["tier"] == "paid")
        .map(|l| l["cost_usd"].as_f64().unwrap_or(0.0))
        .sum();
    assert!(
        spent <= budget + per_request + 1e-9,
        "overshoot: spent ${spent:.4} on {paid_n} paid requests (budget ${budget}, one request ${per_request})"
    );
    assert!(spent >= budget - per_request, "budget used: ${spent:.4}");
    assert!(paid_n < N, "the rest fell back to the next tier");
    let backup_reason = logs
        .iter()
        .find(|l| l["tier"] == "backup")
        .map(|l| l["route_reason"].as_str().unwrap().to_string())
        .unwrap();
    assert!(
        backup_reason.contains("daily budget $0.10 exhausted"),
        "{backup_reason}"
    );
    hub.handle.shutdown().await;
}
