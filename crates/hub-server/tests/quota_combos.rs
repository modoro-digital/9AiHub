//! Quota tracking (ADR-011) and combo models (ADR-012), end to end.

mod common;

use common::*;
use reqwest::Method;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn chat(model: &str) -> Value {
    json!({"model": model, "max_tokens": 16, "messages": [{"role": "user", "content": "hi"}]})
}

/// An OpenAI-style upstream that reports `remaining` of 100 requests left.
async fn upstream_with_headers(remaining: u32, reset: &str) -> MockServer {
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(openai_completion("ok"))
                .insert_header("x-ratelimit-limit-requests", "100")
                .insert_header("x-ratelimit-remaining-requests", remaining.to_string())
                .insert_header("x-ratelimit-reset-requests", reset)
                .insert_header("x-ratelimit-limit-tokens", "10000")
                .insert_header("x-ratelimit-remaining-tokens", "9000")
                .insert_header("x-ratelimit-reset-tokens", "6m0s"),
        )
        .mount(&up)
        .await;
    up
}

async fn quota(hub: &Hub) -> Value {
    let r = hub.get("/api/quota").await;
    assert_eq!(r.status(), 200);
    r.json().await.unwrap()
}

fn account<'a>(q: &'a Value, id: &str) -> &'a Value {
    q["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["account_id"] == id)
        .expect("account in /api/quota")
}

#[tokio::test]
async fn rate_limit_headers_park_an_exhausted_account_until_reset() {
    let hub = hub().await;
    let empty = upstream_with_headers(0, "1h0m0s").await;
    let fine = upstream_with_headers(80, "10s").await;
    let a = hub.add_account("openai", "empty", &empty).await;
    let b = hub.add_account("openai", "fine", &fine).await;

    for _ in 0..5 {
        let r = hub.openai(chat("openai/gpt-6-luna")).await;
        assert_eq!(r.status(), 200);
    }
    // The empty key answered once, then was skipped until its reset.
    assert_eq!(empty.received_requests().await.unwrap().len(), 1);
    assert!(fine.received_requests().await.unwrap().len() >= 4);

    let q = quota(&hub).await;
    let ea = account(&q, &a);
    assert_eq!(ea["source"], "headers");
    assert_eq!(ea["status"], "exhausted");
    assert_eq!(ea["used_pct"], 100.0);
    let reset = ea["reset_at_ms"].as_i64().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    assert!(
        reset > now + 3_500_000 && reset <= now + 3_600_000,
        "{reset} vs {now}"
    );
    let windows = ea["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0]["model"], "gpt-6-luna");
    let fb = account(&q, &b);
    assert_eq!(fb["status"], "ok");
    assert_eq!(fb["used_pct"], 20.0);

    // Health (and so the `health` SSE event) carries the signal.
    let h = hub.health(&a).await;
    assert_eq!(h["quota_used_pct"], 100.0);
    assert_eq!(h["quota_source"], "headers");
    assert_eq!(h["state"], "cooldown");

    // No key material anywhere in the quota document.
    let text = q.to_string();
    assert!(!text.contains("key-empty") && !text.contains("key-fine"));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn manual_daily_limit_blocks_the_account() {
    let hub = hub().await;
    // An upstream without rate-limit headers: only the manual limit applies.
    let plain = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("ok")))
        .mount(&plain)
        .await;
    let a = hub.add_account("openai", "capped", &plain).await;

    let r = hub
        .send_json(
            Method::PUT,
            "/api/quota/config",
            json!({"accounts": {(a.clone()): {"daily_requests": 2, "timezone": "UTC"}}}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());

    for i in 1..=2 {
        assert_eq!(hub.openai(chat("openai/gpt-6-luna")).await.status(), 200);
        hub.logs(i).await;
    }
    // The record path counts asynchronously; wait until the block is in place.
    let mut blocked = false;
    for _ in 0..50 {
        if hub.health(&a).await["state"] == "exhausted" {
            blocked = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(blocked, "manual limit reached");
    let r = hub.openai(chat("openai/gpt-6-luna")).await;
    assert_eq!(r.status(), 503);
    let msg = r.text().await.unwrap();
    assert!(
        msg.contains("quota exhausted (daily requests 2/2)"),
        "{msg}"
    );
    assert_eq!(plain.received_requests().await.unwrap().len(), 2);

    let q = quota(&hub).await;
    let acc = account(&q, &a);
    assert_eq!(acc["source"], "manual");
    assert_eq!(acc["status"], "exhausted");
    let line = &acc["manual"]["lines"][0];
    assert_eq!(line["name"], "daily requests");
    assert_eq!(line["used"], 2.0);
    assert_eq!(line["limit"], 2.0);

    // Raising the limit lifts the block immediately.
    let r = hub
        .send_json(
            Method::PUT,
            "/api/quota/config",
            json!({"accounts": {(a.clone()): {"daily_requests": 10, "timezone": "UTC"}}}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(hub.openai(chat("openai/gpt-6-luna")).await.status(), 200);

    // Validation.
    for bad in [
        json!({"accounts": {"nope": {"daily_requests": 1}}}),
        json!({"providers": {"nope": {"daily_requests": 1}}}),
        json!({"providers": {"openai": {"daily_requests": 1, "timezone": "Mars/Base"}}}),
        json!({"providers": {"openai": {"daily_requests": 1, "reset_day": 31}}}),
    ] {
        let r = hub
            .send_json(Method::PUT, "/api/quota/config", bad.clone())
            .await;
        assert_eq!(r.status(), 400, "{bad}");
    }
    hub.handle.shutdown().await;
}

async fn two_model_upstream(hub: &Hub) -> MockServer {
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("OK")))
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;
    up
}

async fn last_model(up: &MockServer) -> String {
    let reqs = up.received_requests().await.unwrap();
    let v: Value = serde_json::from_slice(&reqs.last().unwrap().body).unwrap();
    v["model"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn combos_crud_routing_models_and_test() {
    let hub = hub().await;
    let up = two_model_upstream(&hub).await;

    let r = hub
        .post(
            "/api/combos",
            json!({"name": "My-Coder", "description": "team default",
                   "targets": ["openai/gpt-6.2-sol", {"target": "openai/gpt-6-luna", "weight": 2}]}),
        )
        .await;
    assert_eq!(r.status(), 201);
    let c: Value = r.json().await.unwrap();
    assert_eq!(c["name"], "my-coder");
    assert_eq!(c["strategy"], "fallback");

    // Clashes and bad input.
    for (body, why) in [
        (
            json!({"name": "my-coder", "targets": ["openai/gpt-6-luna"]}),
            "exists",
        ),
        (
            json!({"name": "balanced", "targets": ["openai/gpt-6-luna"]}),
            "profile",
        ),
        (
            json!({"name": "openai", "targets": ["openai/gpt-6-luna"]}),
            "provider",
        ),
        (
            json!({"name": "hubx", "targets": ["openai/gpt-6-luna"]}),
            "hub",
        ),
        (json!({"name": "x", "targets": ["openai/nope"]}), "catalog"),
        (json!({"name": "x", "targets": []}), "targets"),
    ] {
        let r = hub.post("/api/combos", body.clone()).await;
        assert_eq!(r.status(), 400, "{body}");
        let msg = r.text().await.unwrap();
        assert!(msg.contains(why), "{body}: {msg}");
    }

    // Every wire format resolves the combo; the first target answers.
    let r = hub.openai(chat("my-coder")).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-9aihub-route"], "openai/gpt-6.2-sol");
    assert_eq!(last_model(&up).await, "gpt-6.2-sol");
    let r = hub.anthropic(chat("hub/my-coder")).await;
    assert_eq!(r.status(), 200);
    let r = hub
        .http
        .post(hub.url("/v1/responses"))
        .bearer_auth(&hub.key)
        .json(&json!({"model": "MY-CODER", "input": "hi", "max_output_tokens": 16}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let logs = hub.logs(3).await;
    assert_eq!(logs[0]["profile"], "my-coder");

    // Listed in /v1/models and /api/models.
    let m: Value = hub.get_proxy("/v1/models").await.json().await.unwrap();
    assert!(m["data"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["id"] == "my-coder"));
    let m: Value = hub.get("/api/models").await.json().await.unwrap();
    let entry = m
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "my-coder")
        .unwrap()
        .clone();
    assert_eq!(entry["provider"], "combo");
    assert_eq!(entry["available"], true);

    // Test button: tiny request, reports who answered.
    let t: Value = hub
        .post("/api/combos/my-coder/test", json!({}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(t["ok"], true, "{t}");
    assert_eq!(t["answered_by"], "openai/gpt-6.2-sol");
    assert_eq!(t["attempts"], 1);

    // Update: reorder + strategy; rename keeps it unique.
    let r = hub
        .send_json(
            Method::PUT,
            "/api/combos/my-coder",
            json!({"name": "my-coder", "strategy": "cheapest-first",
                   "targets": ["openai/gpt-6.2-sol", "openai/gpt-6-luna"]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    hub.openai(chat("my-coder")).await;
    assert_eq!(last_model(&up).await, "gpt-6-luna", "cheapest first");

    // model_map can point at it; delete is refused while it does.
    let s: Value = hub.get("/api/settings").await.json().await.unwrap();
    let mut s2 = s.clone();
    s2["model_map"] = json!({"gpt-*": "my-coder"});
    let r = hub.send_json(Method::PUT, "/api/settings", s2).await;
    assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
    let r = hub
        .send_json(Method::DELETE, "/api/combos/my-coder", json!({}))
        .await;
    assert_eq!(r.status(), 400);
    hub.send_json(Method::PUT, "/api/settings", s).await;
    let r = hub
        .send_json(Method::DELETE, "/api/combos/my-coder", json!({}))
        .await;
    assert_eq!(r.status(), 204);
    let list: Value = hub.get("/api/combos").await.json().await.unwrap();
    assert_eq!(list, json!([]));
    hub.handle.shutdown().await;
}

async fn create_key(hub: &Hub, body: Value) -> (String, String) {
    let r = hub.post("/api/keys", body).await;
    assert_eq!(r.status(), 201, "create key");
    let v: Value = r.json().await.unwrap();
    (
        v["key"]["id"].as_str().unwrap().to_string(),
        v["token"].as_str().unwrap().to_string(),
    )
}

async fn call_with(hub: &Hub, key: &str, model: &str) -> reqwest::Response {
    hub.http
        .post(hub.url("/v1/chat/completions"))
        .bearer_auth(key)
        .json(&chat(model))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn hub_key_allowlist_applies_to_combo_targets() {
    let hub = hub().await;
    let up = two_model_upstream(&hub).await;
    let r = hub
        .post(
            "/api/combos",
            json!({"name": "my-coder", "targets": ["openai/gpt-6.2-sol", "openai/gpt-6-luna"]}),
        )
        .await;
    assert_eq!(r.status(), 201);

    // A glob grants the combo name, but only the targets it also matches.
    let (_, k) = create_key(
        &hub,
        json!({"name": "glob", "models": ["my-*", "openai/gpt-6-luna"]}),
    )
    .await;
    let r = call_with(&hub, &k, "my-coder").await;
    assert_eq!(r.status(), 200);
    assert_eq!(last_model(&up).await, "gpt-6-luna");

    // Nothing in the combo is allowed → 403.
    let (_, k) = create_key(&hub, json!({"name": "none", "models": ["my-*"]})).await;
    let r = call_with(&hub, &k, "my-coder").await;
    assert_eq!(r.status(), 403);
    assert!(r.text().await.unwrap().contains("none of the targets"));

    // Naming the combo exactly grants all of it.
    let (_, k) = create_key(&hub, json!({"name": "exact", "models": ["my-coder"]})).await;
    let r = call_with(&hub, &k, "my-coder").await;
    assert_eq!(r.status(), 200);
    assert_eq!(last_model(&up).await, "gpt-6.2-sol");
    // …but not the targets directly.
    let r = call_with(&hub, &k, "openai/gpt-6.2-sol").await;
    assert_eq!(r.status(), 403);
    // /v1/models for that key lists the combo.
    let m: Value = hub
        .http
        .get(hub.url("/v1/models"))
        .bearer_auth(&k)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ids: Vec<&str> = m["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["my-coder"]);

    // A key without the combo name cannot call it at all.
    let (_, k) = create_key(&hub, json!({"name": "other", "models": ["openai/*"]})).await;
    assert_eq!(call_with(&hub, &k, "my-coder").await.status(), 403);
    hub.handle.shutdown().await;
}

async fn login(hub: &Hub, name: &str, pw: &str) -> (String, String) {
    let r = hub
        .http
        .post(hub.url("/auth/login"))
        .json(&json!({"username": name, "password": pw}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let cookie = r
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|c| c.contains("9aihub_session="))
        .map(|c| c.split(';').next().unwrap().to_string())
        .unwrap();
    let v: Value = r.json().await.unwrap();
    (cookie, v["csrf"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn quota_and_combo_api_auth() {
    let hub = hub().await;
    let _up = two_model_upstream(&hub).await;
    for (u, role) in [("owner", "owner"), ("bob", "user")] {
        let r = hub
            .post(
                "/api/users",
                json!({"username": u, "password": "password-1234", "role": role}),
            )
            .await;
        assert_eq!(r.status(), 201);
    }
    create_key(
        &hub,
        json!({"name": "bob-key", "user": "bob", "daily_tokens": 1000}),
    )
    .await;
    create_key(&hub, json!({"name": "team-key", "monthly_usd": 5.0})).await;

    let (cookie, csrf) = login(&hub, "bob", "password-1234").await;
    let as_bob = |m: Method, p: &str| {
        hub.http
            .request(m, hub.url(p))
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
    };
    // Basic accounts: no admin quota or combo endpoints, reads or writes.
    for (m, p) in [
        (Method::GET, "/api/quota"),
        (Method::PUT, "/api/quota/config"),
        (Method::POST, "/api/quota/refresh"),
        (Method::GET, "/api/combos"),
        (Method::POST, "/api/combos"),
        (Method::PUT, "/api/combos/x"),
        (Method::DELETE, "/api/combos/x"),
        (Method::POST, "/api/combos/x/test"),
    ] {
        let r = as_bob(m.clone(), p).json(&json!({})).send().await.unwrap();
        assert_eq!(r.status(), 403, "{m} {p}");
    }
    // …but their own keys' quota.
    let r = as_bob(Method::GET, "/api/me/quota").send().await.unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    let keys = v["keys"].as_array().unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0]["name"], "bob-key");
    assert_eq!(keys[0]["lines"][0]["name"], "daily tokens");
    assert_eq!(keys[0]["lines"][0]["limit"], 1000.0);
    assert!(v["accounts"].as_array().unwrap().is_empty());
    assert!(v.get("config").is_none());

    // The owner sees every key and the accounts.
    let q = quota(&hub).await;
    assert_eq!(q["keys"].as_array().unwrap().len(), 2);
    assert_eq!(q["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(q["warn_at_pct"], 80.0);

    // Viewer: accounts without ids or labels, no keys.
    let share: Value = hub
        .post("/api/share", json!({}))
        .await
        .json()
        .await
        .unwrap();
    let token = share["token"].as_str().unwrap();
    let r = hub
        .http
        .get(hub.url("/view/api/quota"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    let acc = &v["accounts"][0];
    assert!(
        acc.get("account_id").is_none() && acc.get("label").is_none(),
        "{acc}"
    );
    assert_eq!(acc["provider"], "openai");
    assert!(v["keys"].as_array().unwrap().is_empty());
    // The viewer cannot reach the admin quota.
    let r = hub
        .http
        .get(hub.url("/api/quota"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    hub.handle.shutdown().await;
}
