//! Server pieces the desktop Chat screen relies on: CORS-exposed route headers
//! and model capabilities in `/api/models`.

mod common;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn proxy_route_headers_are_exposed_to_the_webview() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("hi")))
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;

    // Preflight from the Tauri webview origin.
    let r = hub
        .http
        .request(reqwest::Method::OPTIONS, hub.url("/v1/chat/completions"))
        .header("origin", "tauri://localhost")
        .header("access-control-request-method", "POST")
        .header(
            "access-control-request-headers",
            "authorization,content-type",
        )
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "preflight {}", r.status());
    assert_eq!(
        r.headers()["access-control-allow-origin"],
        "tauri://localhost"
    );

    // The real request: route headers are present and exposed.
    let r = hub
        .http
        .post(hub.url("/v1/chat/completions"))
        .header("origin", "tauri://localhost")
        .bearer_auth(&hub.key)
        .json(
            &json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": "hi"}]}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let h = r.headers();
    assert_eq!(h["access-control-allow-origin"], "tauri://localhost");
    let exposed = h["access-control-expose-headers"]
        .to_str()
        .unwrap()
        .to_ascii_lowercase();
    assert!(exposed.contains("x-9aihub-route"), "{exposed}");
    assert!(exposed.contains("x-9aihub-attempts"), "{exposed}");
    assert!(h["x-9aihub-route"]
        .to_str()
        .unwrap()
        .starts_with("openai/gpt-6-luna"));
    assert_eq!(h["x-9aihub-attempts"], "1");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn models_carry_caps_and_names() {
    let hub = hub().await;
    let up = MockServer::start().await;
    hub.add_account("openai", "a", &up).await;
    let v: Value = hub.get("/api/models").await.json().await.unwrap();
    let arr = v.as_array().unwrap();

    let luna = arr.iter().find(|m| m["id"] == "openai/gpt-6-luna").unwrap();
    assert_eq!(luna["name"], "GPT-6 Luna");
    assert_eq!(luna["max_output"], 128000);
    let caps: Vec<&str> = luna["caps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert!(caps.contains(&"vision"), "{caps:?}");
    assert!(caps.contains(&"streaming"), "{caps:?}");

    // Every entry has a caps array, even unavailable ones.
    assert!(arr.iter().all(|m| m["caps"].is_array()));

    // A profile's caps are the union over targets with an enabled account.
    hub.set_profiles(json!({"default_profile": "p", "profiles": [
        {"id": "p", "description": "Test", "tiers": [{"name": "t", "targets": [
            "openai/gpt-6-luna", "anthropic/claude-haiku-5-5"
        ]}]},
        {"id": "none", "tiers": [{"name": "t", "targets": ["anthropic/claude-haiku-5-5"]}]}
    ]}))
    .await;
    let v: Value = hub.get("/api/models").await.json().await.unwrap();
    let arr = v.as_array().unwrap();
    let p = arr.iter().find(|m| m["id"] == "hub/p").unwrap();
    assert_eq!(p["available"], true);
    assert_eq!(p["name"], "Test");
    assert!(p["caps"].as_array().unwrap().contains(&json!("vision")));
    let none = arr.iter().find(|m| m["id"] == "hub/none").unwrap();
    assert_eq!(none["available"], false);
    assert_eq!(none["caps"], json!([]));
    assert!(none.get("name").is_none());
    hub.handle.shutdown().await;
}
