//! Custom OpenAI-/Anthropic-compatible endpoints (`/api/custom-providers`).

mod common;

use common::*;
use reqwest::Method;
use serde_json::{json, Value};
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn provider(hub: &Hub, id: &str) -> Option<Value> {
    let v: Value = hub.get("/api/providers").await.json().await.expect("json");
    v.as_array()
        .expect("array")
        .iter()
        .find(|p| p["id"] == id)
        .cloned()
}

#[tokio::test]
async fn create_route_and_delete_openai_compatible() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer sk-local-123"))
        .and(body_partial_json(json!({"model": "qwen3-coder"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("hi from lm")))
        .mount(&up)
        .await;

    let r = hub
        .post(
            "/api/custom-providers",
            json!({
                "name": "My LM Studio",
                "wire": "openai-chat",
                "base_url": format!("{}/v1/", up.uri()),
                "models": [{"id": "qwen3-coder", "context": 32768, "input_per_mtok": 0.5, "output_per_mtok": 1.5}],
                "api_key": "sk-local-123"
            }),
        )
        .await;
    assert_eq!(r.status(), 201);
    let created: Value = r.json().await.expect("json");
    let id = created["provider"]["id"].as_str().expect("id").to_string();
    assert_eq!(id, "custom-my-lm-studio");
    assert_eq!(created["provider"]["base_url"], up.uri());
    let acc_id = created["account"]["id"].as_str().expect("acc").to_string();
    let secrets_file = hub.dir.path().join("secrets.json");
    let has_secret = || {
        std::fs::read_to_string(&secrets_file)
            .unwrap_or_default()
            .contains(&acc_id)
    };
    assert!(has_secret(), "secret stored for the new account");

    // File on disk, validated by the same parser.
    let file = hub.dir.path().join("providers").join(format!("{id}.toml"));
    let src = std::fs::read_to_string(&file).expect("file written");
    let parsed = hub_registry::Registry::parse_provider("x.toml", &src).expect("parses");
    assert_eq!(parsed.tier, "custom");
    assert!(!src.contains("sk-local-123"), "key must not be in the file");

    // Listed and marked custom.
    let p = provider(&hub, &id).await.expect("listed");
    assert_eq!(p["custom"], true);
    assert_eq!(p["tier"], "custom");
    assert_eq!(p["wire"], "openai-chat");
    assert_eq!(p["models"][0]["context"], 32768);
    assert_eq!(p["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(provider(&hub, "openai").await.unwrap()["custom"], false);

    // A second one with the same name gets a unique id.
    let r = hub
        .post(
            "/api/custom-providers",
            json!({"name": "My LM Studio", "wire": "anthropic-messages",
                   "base_url": "http://127.0.0.1:9", "models": [{"id": "m"}]}),
        )
        .await;
    assert_eq!(r.status(), 201);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["provider"]["id"], "custom-my-lm-studio-2");
    assert_eq!(v["provider"]["auth"]["kind"], "none");

    // Routable through the proxy right away (registry hot reload).
    let r = hub
        .openai(json!({"model": format!("{id}/qwen3-coder"),
                       "messages": [{"role": "user", "content": "hello"}]}))
        .await;
    assert_eq!(r.status(), 200);
    let body: Value = r.json().await.unwrap();
    assert_eq!(body["choices"][0]["message"]["content"], "hi from lm");
    // Open catalog: unlisted models pass through too.
    let models: Value = hub.get("/api/models").await.json().await.unwrap();
    assert!(models
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == format!("{id}/qwen3-coder") && m["available"] == true));

    // Test endpoint works for custom providers.
    let t: Value = hub
        .post(&format!("/api/accounts/{acc_id}/test"), json!({}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(t["ok"], true, "{t}");

    // Referenced by a profile → 409 until removed.
    let mut doc: Value = hub.get("/api/profiles").await.json().await.unwrap();
    doc["profiles"][0]["tiers"][0]["targets"]
        .as_array_mut()
        .unwrap()
        .push(json!(format!("{id}/qwen3-coder")));
    assert_eq!(hub.set_profiles(doc.clone()).await.status(), 200);
    let r = hub
        .send_json(
            Method::DELETE,
            &format!("/api/custom-providers/{id}"),
            json!({}),
        )
        .await;
    assert_eq!(r.status(), 409);
    doc["profiles"][0]["tiers"][0]["targets"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert_eq!(hub.set_profiles(doc).await.status(), 200);

    let r = hub
        .send_json(
            Method::DELETE,
            &format!("/api/custom-providers/{id}"),
            json!({}),
        )
        .await;
    assert_eq!(r.status(), 204);
    assert!(!file.exists());
    assert!(provider(&hub, &id).await.is_none());
    let accounts: Vec<Value> = {
        let v: Value = hub.get("/api/providers").await.json().await.unwrap();
        v.as_array()
            .unwrap()
            .iter()
            .flat_map(|p| p["accounts"].as_array().cloned().unwrap_or_default())
            .collect()
    };
    assert!(accounts.iter().all(|a| a["id"] != acc_id.as_str()));
    assert!(!has_secret(), "secret should be deleted");
    // No longer routable as that provider (falls back / fails, never hits upstream again).
    let hits_before = up.received_requests().await.unwrap().len();
    let _ = hub
        .openai(json!({"model": format!("{id}/qwen3-coder"),
                       "messages": [{"role": "user", "content": "hello"}]}))
        .await;
    assert_eq!(up.received_requests().await.unwrap().len(), hits_before);
    assert_eq!(
        hub.send_json(
            Method::DELETE,
            &format!("/api/custom-providers/{id}"),
            json!({})
        )
        .await
        .status(),
        404
    );
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn anthropic_compatible_uses_x_api_key() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "ak-1"))
        .and(header("anthropic-version", "2023-06-01"))
        .respond_with(ResponseTemplate::new(200).set_body_json(anthropic_message("pong")))
        .mount(&up)
        .await;
    let r = hub
        .post(
            "/api/custom-providers",
            json!({"name": "Proxy Claude", "wire": "anthropic-messages", "base_url": up.uri(),
                   "models": [{"id": "claude-x"}], "api_key": "ak-1"}),
        )
        .await;
    assert_eq!(r.status(), 201);
    let r = hub
        .anthropic(
            json!({"model": "custom-proxy-claude/claude-x", "max_tokens": 10,
                          "messages": [{"role": "user", "content": "ping"}]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["content"][0]["text"], "pong");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn validation_and_path_safety() {
    let hub = hub().await;
    let ok_model = json!([{"id": "m"}]);
    let cases = [
        json!({"name": "", "wire": "openai-chat", "base_url": "http://x.test", "models": ok_model}),
        json!({"name": "x".repeat(65), "wire": "openai-chat", "base_url": "http://x.test", "models": ok_model}),
        json!({"name": "A", "wire": "gemini", "base_url": "http://x.test", "models": ok_model}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "ftp://x.test", "models": ok_model}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "not a url", "models": ok_model}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "http://u:p@x.test", "models": ok_model}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "http://x.test", "models": []}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "http://x.test", "models": [{"id": "has space"}]}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "http://x.test", "models": [{"id": "m", "context": 0}]}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "http://x.test", "models": [{"id": "m", "input_per_mtok": -1}]}),
        json!({"name": "A", "wire": "openai-chat", "base_url": "http://x.test", "models": [{"id": "m"}, {"id": "M"}]}),
    ];
    for body in cases {
        let r = hub.post("/api/custom-providers", body.clone()).await;
        assert_eq!(r.status(), 400, "{body}");
        let v: Value = r.json().await.unwrap();
        assert!(v["error"].is_string());
    }

    // Traversal-looking names become harmless slugs inside the providers dir.
    let r = hub
        .post(
            "/api/custom-providers",
            json!({"name": "../../../etc/passwd", "wire": "openai-chat",
                   "base_url": "http://127.0.0.1:9", "models": ok_model}),
        )
        .await;
    assert_eq!(r.status(), 201);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["provider"]["id"], "custom-etc-passwd");
    assert!(hub
        .dir
        .path()
        .join("providers/custom-etc-passwd.toml")
        .is_file());
    let names: Vec<String> = std::fs::read_dir(hub.dir.path().join("providers"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["custom-etc-passwd.toml".to_string()]);

    // Only custom ids are deletable; odd ids never reach the filesystem.
    for id in [
        "openai",
        "custom-",
        "custom-A",
        "custom-..%2Fx",
        "..%2Fconfig",
    ] {
        let r = hub
            .send_json(
                Method::DELETE,
                &format!("/api/custom-providers/{id}"),
                json!({}),
            )
            .await;
        assert!(
            r.status() == 400 || r.status() == 404,
            "{id}: {}",
            r.status()
        );
    }
    assert!(provider(&hub, "openai").await.is_some());
    assert_eq!(
        hub.send_json(Method::DELETE, "/api/custom-providers/openai", json!({}))
            .await
            .status(),
        400
    );
    hub.handle.shutdown().await;
}
