//! Admin API (`/api/*`) behaviour.

mod common;

use common::*;
use reqwest::Method;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn status_and_stats_shapes() {
    let hub = hub().await;
    let s: Value = hub.get("/api/status").await.json().await.unwrap();
    assert_eq!(s["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(s["host"], "127.0.0.1");
    assert_eq!(
        s["port"].as_u64().unwrap(),
        u64::from(hub.handle.addr.port())
    );
    assert_eq!(s["base_url"], hub.base);
    assert_eq!(s["default_profile"], "balanced");
    assert_eq!(s["squeeze_enabled"], true);
    assert_eq!(s["secrets_backend"], "file");
    assert!(s["uptime_s"].is_u64());

    for (range, n) in [("today", 1), ("7d", 7), ("30d", 30)] {
        let v: Value = hub
            .get(&format!("/api/stats?range={range}"))
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(v["range"], range);
        assert_eq!(v["series"].as_array().unwrap().len(), n);
        assert_eq!(v["stats"]["requests"], 0);
        assert!(v["stats"]["by_provider"].is_array());
    }
    assert_eq!(hub.get("/api/stats?range=1y").await.status(), 400);
    let v: Value = hub.get("/api/requests?limit=5").await.json().await.unwrap();
    assert_eq!(v, json!([]));
    assert_eq!(hub.get("/api/nope").await.status(), 404);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn account_crud_and_test() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("OK")))
        .mount(&up)
        .await;

    // Validation.
    let r = hub
        .post("/api/providers/openai/accounts", json!({"label": "x"}))
        .await;
    assert_eq!(r.status(), 400, "api key required");
    let r = hub
        .post("/api/providers/nope/accounts", json!({"api_key": "k"}))
        .await;
    assert_eq!(r.status(), 404);
    let r = hub
        .post(
            "/api/providers/openai/accounts",
            json!({"api_key": "k", "base_url": "ftp://x"}),
        )
        .await;
    assert_eq!(r.status(), 400);
    // Keyless provider needs no key.
    let r = hub
        .post("/api/providers/ollama/accounts", json!({"label": "Local"}))
        .await;
    assert_eq!(r.status(), 201);

    let r = hub
        .post(
            "/api/providers/openai/accounts",
            json!({"label": "Work", "api_key": "sk-test", "base_url": format!("{}/", up.uri())}),
        )
        .await;
    assert_eq!(r.status(), 201);
    let acc: Value = r.json().await.unwrap();
    let id = acc["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("acc_"));
    assert_eq!(acc["provider"], "openai");
    assert_eq!(acc["enabled"], true);
    assert_eq!(acc["base_url"], up.uri());
    assert!(acc.get("api_key").is_none(), "secret never echoed");

    // Secret lives in the secret store, not the DB/config.
    let secrets = std::fs::read_to_string(hub.dir.path().join("secrets.json")).unwrap();
    assert!(secrets.contains("sk-test"));
    let cfg = std::fs::read_to_string(hub.dir.path().join("config.toml")).unwrap();
    assert!(!cfg.contains("sk-test"));

    let provs: Value = hub.get("/api/providers").await.json().await.unwrap();
    let arr = provs.as_array().unwrap();
    let openai = arr.iter().find(|p| p["id"] == "openai").unwrap();
    assert_eq!(openai["wire"], "openai-chat");
    assert_eq!(openai["auth_kind"], "bearer");
    assert!(openai["models"].as_array().unwrap().len() > 1);
    let a = &openai["accounts"][0];
    assert_eq!(a["id"], id);
    assert_eq!(a["health"]["state"], "ok");
    let anth = arr.iter().find(|p| p["id"] == "anthropic").unwrap();
    assert_eq!(anth["wire"], "anthropic-messages");
    assert_eq!(anth["auth_kind"], "header");
    assert!(anth.get("free_tier").is_none());
    let groq = arr.iter().find(|p| p["id"] == "groq").unwrap();
    assert_eq!(groq["free_tier"]["available"], true);
    assert!(groq["free_tier"]["notes"].is_string());
    assert!(groq["free_tier"]["models"].as_array().unwrap().len() > 1);
    assert!(groq["signup_url"].as_str().unwrap().starts_with("https://"));

    // Test call goes to the cheapest model.
    let r = hub
        .post(&format!("/api/accounts/{id}/test"), json!({}))
        .await;
    assert_eq!(r.status(), 200);
    let t: Value = r.json().await.unwrap();
    assert_eq!(t["ok"], true, "{t}");
    assert_eq!(t["model"], "openai/gpt-6-luna");
    assert!(t["latency_ms"].is_u64());
    let sent: Value =
        serde_json::from_slice(&up.received_requests().await.unwrap()[0].body).unwrap();
    assert_eq!(sent["model"], "gpt-6-luna");
    assert_eq!(
        up.received_requests().await.unwrap()[0].headers["authorization"],
        "Bearer sk-test"
    );

    // Patch: disable + new key.
    let r = hub
        .send_json(
            Method::PATCH,
            &format!("/api/accounts/{id}"),
            json!({"enabled": false, "label": "Work 2", "api_key": "sk-new"}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let acc: Value = r.json().await.unwrap();
    assert_eq!(acc["enabled"], false);
    assert_eq!(acc["label"], "Work 2");
    let provs: Value = hub.get("/api/providers").await.json().await.unwrap();
    let openai = provs
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "openai")
        .unwrap();
    assert_eq!(openai["accounts"][0]["health"]["state"], "disabled");
    // Explicit model, failing upstream.
    let r = hub
        .post(
            &format!("/api/accounts/{id}/test"),
            json!({"model": "openai/gpt-6.2-sol"}),
        )
        .await;
    let t: Value = r.json().await.unwrap();
    assert_eq!(t["model"], "openai/gpt-6.2-sol");
    let last = up.received_requests().await.unwrap();
    assert_eq!(
        last.last().unwrap().headers["authorization"],
        "Bearer sk-new"
    );

    let r = hub
        .send_json(Method::DELETE, &format!("/api/accounts/{id}"), json!({}))
        .await;
    assert_eq!(r.status(), 204);
    let r = hub
        .send_json(Method::DELETE, &format!("/api/accounts/{id}"), json!({}))
        .await;
    assert_eq!(r.status(), 404);
    let secrets = std::fs::read_to_string(hub.dir.path().join("secrets.json")).unwrap();
    assert!(!secrets.contains("sk-new"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn test_account_reports_upstream_error() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}})))
        .mount(&up)
        .await;
    let id = hub.add_account("anthropic", "bad", &up).await;
    let t: Value = hub
        .post(&format!("/api/accounts/{id}/test"), json!({}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(t["ok"], false);
    assert!(
        t["error"].as_str().unwrap().contains("invalid x-api-key"),
        "{t}"
    );
    assert_eq!(t["model"], "anthropic/claude-haiku-5-5");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn profiles_validation_and_persistence() {
    let hub = hub().await;
    let doc: Value = hub.get("/api/profiles").await.json().await.unwrap();
    assert_eq!(doc["default_profile"], "balanced");
    let ids: Vec<&str> = doc["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec!["best", "balanced", "subscription", "cheap", "free"]
    );

    let tier = json!({"name": "t1", "targets": ["openai/gpt-6-luna"]});
    let bad = [
        json!({"default_profile": "a", "profiles": [{"id": "a", "tiers": [tier]}, {"id": "a", "tiers": [tier]}]}),
        json!({"default_profile": "a", "profiles": [{"id": "a", "tiers": []}]}),
        json!({"default_profile": "a", "profiles": [{"id": "a", "tiers": [{"name": "t", "targets": []}]}]}),
        json!({"default_profile": "a", "profiles": [{"id": "a", "tiers": [{"name": "t", "targets": ["nope/model"]}]}]}),
        json!({"default_profile": "a", "profiles": [{"id": "a", "tiers": [{"name": "t", "targets": ["gpt-6-luna"]}]}]}),
        json!({"default_profile": "a", "profiles": [{"id": "a", "tiers": [{"name": "t", "targets": ["openai/not-a-model"]}]}]}),
        json!({"default_profile": "zzz", "profiles": [{"id": "a", "tiers": [tier]}]}),
        json!({"default_profile": "a", "profiles": [{"id": "a", "tiers": [{"name": "t", "targets": ["openai/gpt-6-luna"], "daily_budget_usd": -1.0}]}]}),
    ];
    for (i, b) in bad.iter().enumerate() {
        let r = hub.set_profiles(b.clone()).await;
        assert_eq!(r.status(), 400, "case {i}");
        let v: Value = r.json().await.unwrap();
        assert!(v["error"].is_string());
    }

    let mut doc = doc;
    doc["profiles"][1]["tiers"][0]["daily_budget_usd"] = json!(5.0);
    doc["profiles"].as_array_mut().unwrap().push(json!({
        "id": "local-only", "description": "Ollama", "tiers": [{"name": "local", "targets": ["ollama/some-pulled-model:7b"]}]
    }));
    doc["default_profile"] = json!("hub/cheap");
    let r = hub.set_profiles(doc).await;
    assert_eq!(r.status(), 200);
    let saved: Value = r.json().await.unwrap();
    assert_eq!(saved["default_profile"], "cheap");
    assert_eq!(saved["profiles"].as_array().unwrap().len(), 6);

    let cfg = std::fs::read_to_string(hub.dir.path().join("config.toml")).unwrap();
    assert!(cfg.contains("local-only"));
    assert!(cfg.contains("default_profile = \"cheap\""));
    let st: Value = hub.get("/api/status").await.json().await.unwrap();
    assert_eq!(st["default_profile"], "cheap");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn settings_roundtrip_and_validation() {
    let hub = hub().await;
    let s: Value = hub.get("/api/settings").await.json().await.unwrap();
    assert_eq!(s["squeeze"]["enabled"], true);
    assert_eq!(s["retention_days"], 30);
    assert_eq!(s["model_map"], json!({}));

    let mut bad = s.clone();
    bad["retention_days"] = json!(0);
    assert_eq!(
        hub.send_json(Method::PUT, "/api/settings", bad)
            .await
            .status(),
        400
    );
    let mut bad = s.clone();
    bad["model_map"] = json!({"gpt-*": "hub/missing"});
    assert_eq!(
        hub.send_json(Method::PUT, "/api/settings", bad)
            .await
            .status(),
        400
    );
    let mut bad = s.clone();
    bad["model_map"] = json!({"gpt-*": "nope/x"});
    assert_eq!(
        hub.send_json(Method::PUT, "/api/settings", bad)
            .await
            .status(),
        400
    );

    let mut good = s.clone();
    good["retention_days"] = json!(7);
    good["squeeze"]["exempt_tools"] = json!(["MyRead", "  "]);
    good["model_map"] = json!({"gpt-*": "hub/cheap", "claude-*": "anthropic/claude-haiku-5-5"});
    let r = hub.send_json(Method::PUT, "/api/settings", good).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["retention_days"], 7);
    assert_eq!(v["squeeze"]["exempt_tools"], json!(["MyRead"]));
    assert_eq!(v["model_map"]["gpt-*"], "hub/cheap");

    // Removing a profile that model_map points to is rejected.
    let r = hub
        .set_profiles(json!({"default_profile": "balanced", "profiles": [
            {"id": "balanced", "tiers": [{"name": "t", "targets": ["openai/gpt-6-luna"]}]}
        ]}))
        .await;
    assert_eq!(r.status(), 400);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn models_and_clients() {
    let hub = hub().await;
    let up = MockServer::start().await;
    hub.add_account("openai", "a", &up).await;
    let v: Value = hub.get("/api/models").await.json().await.unwrap();
    let arr = v.as_array().unwrap();
    let bal = arr.iter().find(|m| m["id"] == "hub/balanced").unwrap();
    assert_eq!(bal["available"], true);
    let luna = arr.iter().find(|m| m["id"] == "openai/gpt-6-luna").unwrap();
    assert_eq!(luna["available"], true);
    assert_eq!(luna["provider"], "openai");
    assert!(luna["context"].as_u64().unwrap() > 0);
    let claude = arr
        .iter()
        .find(|m| m["id"] == "anthropic/claude-haiku-5-5")
        .unwrap();
    assert_eq!(claude["available"], false);

    let r = hub.get("/api/clients").await;
    assert_eq!(r.status(), 200);
    let clients: Value = r.json().await.unwrap();
    let ids: Vec<&str> = clients
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, hub_connect::SUPPORTED.to_vec());
    assert!(clients[0]["description"].as_str().unwrap().len() > 10);
    assert_eq!(clients[0]["mappable"], true);

    // Details: model slots for Claude Code (read-only; nothing is written).
    let r = hub.get("/api/clients/claude-code").await;
    assert_eq!(r.status(), 200);
    let d: Value = r.json().await.unwrap();
    assert_eq!(d["id"], "claude-code");
    assert_eq!(d["protocol"], "anthropic");
    let slots: Vec<&str> = d["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["key"].as_str().unwrap())
        .collect();
    assert_eq!(slots, vec!["opus", "sonnet", "haiku", "subagent", "model"]);
    assert_eq!(hub.get("/api/clients/nope").await.status(), 404);

    // Preview renders the mapping without touching any file.
    let r = hub
        .post(
            "/api/clients/claude-code/preview",
            json!({"model_overrides": {"opus": "hub/best"}}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert!(v["instructions"]
        .as_str()
        .unwrap()
        .contains("\"ANTHROPIC_DEFAULT_OPUS_MODEL\": \"hub/best\""));
    // Unknown slot: 400 before any file is read or written.
    let r = hub
        .post(
            "/api/clients/claude-code/connect",
            json!({"model_overrides": {"gpt": "hub/best"}}),
        )
        .await;
    assert_eq!(r.status(), 400);
    // Manual clients answer 409 with instructions (no file is touched).
    let r = hub.post("/api/clients/cursor/connect", json!({})).await;
    assert_eq!(r.status(), 409);
    let v: Value = r.json().await.unwrap();
    assert!(v["error"].as_str().unwrap().contains("manually"));
    let r = hub.post("/api/clients/nope/connect", json!({})).await;
    assert_eq!(r.status(), 404);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn port_in_use_error_is_clear() {
    let hub = hub().await;
    let dir = tempfile::tempdir().unwrap();
    let err = hub_server::start(hub_server::ServerOptions {
        paths: hub_store::Paths::under(dir.path()),
        host: Some("127.0.0.1".into()),
        port: Some(hub.handle.addr.port()),
    })
    .await
    .err()
    .expect("must fail");
    assert!(err.to_string().contains("is in use"), "{err}");
    let err = hub_server::start(hub_server::ServerOptions {
        paths: hub_store::Paths::under(dir.path()),
        host: Some("0.0.0.0".into()),
        port: Some(0),
    })
    .await
    .err()
    .expect("non-loopback refused");
    assert!(err.to_string().contains("non-loopback"), "{err}");
    hub.handle.shutdown().await;
}
