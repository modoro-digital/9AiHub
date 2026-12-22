//! Read-only Viewer API (`/view/api/*`, ADR-007): auth, tunnels, Host
//! allowlist for view hosts, rate limit and redaction.

mod common;

use std::time::Duration;

use common::*;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const VIEW_ENDPOINTS: &[&str] = &[
    "/view/api/status",
    "/view/api/stats?range=today",
    "/view/api/stats?range=all",
    "/view/api/usage/breakdown?range=today&by=provider",
    "/view/api/usage/breakdown?range=today&by=model",
    "/view/api/usage/breakdown?range=today&by=client",
    "/view/api/usage/breakdown?range=today&by=profile",
    "/view/api/topology?window=15m",
    "/view/api/requests?limit=100",
    "/view/api/providers",
];

impl Hub {
    async fn enable_share(&self, body: Value) -> Value {
        let r = self.post("/api/share", body).await;
        assert_eq!(r.status(), 200, "POST /api/share");
        r.json().await.unwrap()
    }

    async fn viewer_token(&self) -> String {
        let v = self.enable_share(json!({})).await;
        v["token"].as_str().expect("token").to_string()
    }

    async fn view(&self, path: &str, token: Option<&str>) -> reqwest::Response {
        let mut rb = self.http.get(self.url(path));
        if let Some(t) = token {
            rb = rb.bearer_auth(t);
        }
        rb.send().await.expect("send")
    }

    async fn with_host(&self, path: &str, host: &str, token: &str) -> reqwest::Response {
        self.http
            .get(self.url(path))
            .header("host", host)
            .bearer_auth(token)
            .send()
            .await
            .expect("send")
    }
}

#[tokio::test]
async fn sharing_is_off_by_default_and_toggles() {
    let hub = hub().await;
    let s: Value = hub.get("/api/share").await.json().await.unwrap();
    assert_eq!(s["enabled"], false);
    assert!(s["token"].is_null());
    let r = hub.view("/view/api/status", None).await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN, "sharing off");
    let cfg = std::fs::read_to_string(hub.dir.path().join("config.toml")).unwrap();
    assert!(!cfg.contains("viewer_token"));

    // Create.
    let s = hub.enable_share(json!({})).await;
    let t1 = s["token"].as_str().unwrap().to_string();
    assert!(t1.starts_with("sk-hub-view-"), "{t1}");
    assert_ne!(t1, hub.admin);
    assert_ne!(t1, hub.key);
    assert_eq!(
        s["local_link"].as_str().unwrap(),
        format!("{}/#/?view={t1}", hub.base)
    );
    // Persisted (0600 config) and idempotent.
    let cfg = std::fs::read_to_string(hub.dir.path().join("config.toml")).unwrap();
    assert!(cfg.contains(&t1));
    assert_eq!(
        hub.enable_share(json!({})).await["token"].as_str(),
        Some(t1.as_str())
    );
    assert_eq!(hub.view("/view/api/status", Some(&t1)).await.status(), 200);

    // Rotate: old token stops working.
    let t2 = hub.enable_share(json!({"rotate": true})).await["token"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(t1, t2);
    assert_eq!(hub.view("/view/api/status", Some(&t1)).await.status(), 401);
    assert_eq!(hub.view("/view/api/status", Some(&t2)).await.status(), 200);

    // Revoke.
    let r = hub.send_json(Method::DELETE, "/api/share", json!({})).await;
    assert_eq!(r.status(), 200);
    let s: Value = r.json().await.unwrap();
    assert_eq!(s["enabled"], false);
    assert_eq!(hub.view("/view/api/status", Some(&t2)).await.status(), 403);
    let cfg = std::fs::read_to_string(hub.dir.path().join("config.toml")).unwrap();
    assert!(!cfg.contains(&t2));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn viewer_auth_is_separate_from_admin_and_proxy() {
    let hub = hub().await;
    let view = hub.viewer_token().await;

    // /view: only the viewer token.
    assert_eq!(hub.view("/view/api/status", None).await.status(), 401);
    assert_eq!(
        hub.view(
            "/view/api/status",
            Some("sk-hub-view-wrongwrongwrongwrongwrongwrong12")
        )
        .await
        .status(),
        401
    );
    assert_eq!(
        hub.view("/view/api/status", Some(&view[..view.len() - 1]))
            .await
            .status(),
        401
    );
    assert_eq!(
        hub.view("/view/api/status", Some(&hub.admin))
            .await
            .status(),
        401,
        "admin token is not a viewer token"
    );
    assert_eq!(
        hub.view("/view/api/status", Some(&hub.key)).await.status(),
        401,
        "proxy key is not a viewer token"
    );
    let r = hub
        .http
        .get(hub.url("/view/api/status"))
        .header("x-api-key", &view)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401, "bearer only");
    let r = hub.view("/view/api/status", Some(&view)).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["cache-control"], "no-store");
    assert_eq!(r.headers()["x-frame-options"], "DENY");
    let s: Value = r.json().await.unwrap();
    assert_eq!(s["role"], "viewer");
    for k in ["api_key", "host", "port", "base_url", "secrets_backend"] {
        assert!(s.get(k).is_none(), "status leaks {k}: {s}");
    }

    // Viewer token is useless on /api and /v1.
    assert_eq!(hub.view("/api/status", Some(&view)).await.status(), 401);
    assert_eq!(hub.view("/api/share", Some(&view)).await.status(), 401);
    assert_eq!(hub.view("/v1/models", Some(&view)).await.status(), 401);
    let r = hub
        .http
        .post(hub.url("/v1/chat/completions"))
        .header("x-api-key", &view)
        .json(&json!({"model": "x", "messages": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);

    // Read-only: no write methods, no admin-only data under /view.
    let r = hub
        .http
        .post(hub.url("/view/api/providers"))
        .bearer_auth(&view)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::METHOD_NOT_ALLOWED);
    for p in [
        "/view/api/settings",
        "/view/api/profiles",
        "/view/api/clients",
        "/view/api/share",
        "/view/api/models",
    ] {
        assert_eq!(hub.view(p, Some(&view)).await.status(), 404, "{p}");
    }
    // Unknown viewer paths still need the token.
    assert_eq!(hub.view("/view/api/settings", None).await.status(), 401);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn viewer_link_is_local_only_tunnels_need_login() {
    // ADR-008: through a tunnel nothing is anonymous, not even the viewer.
    let hub = hub().await;
    let view = hub.viewer_token().await;
    let proxied = |rb: reqwest::RequestBuilder| {
        rb.header("x-forwarded-for", "203.0.113.9")
            .header("x-forwarded-host", "quiet-lamp.trycloudflare.com")
            .header("forwarded", "for=203.0.113.9;proto=https")
            .header("cf-connecting-ip", "203.0.113.9")
    };
    let r = proxied(hub.http.get(hub.url("/view/api/stats?range=today")))
        .bearer_auth(&view)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN, "viewer through a tunnel");
    // Locally it still works.
    assert_eq!(
        hub.view("/view/api/status", Some(&view)).await.status(),
        200
    );
    // Admin API stays loopback-only and proxy-free, even with the right token.
    for p in ["/api/status", "/api/share"] {
        let r = proxied(hub.http.get(hub.url(p)))
            .bearer_auth(&hub.admin)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "{p}");
    }
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn tunnel_hosts_pass_the_allowlist_only_while_public_access_is_on() {
    let hub = hub().await;
    let view = hub.viewer_token().await;
    let host = "quiet-lamp-river.trycloudflare.com";
    let env_host = "viewer-env-test.example.ts.net";

    // Not recorded: refused everywhere.
    assert_eq!(
        hub.with_host("/view/api/status", host, &view)
            .await
            .status(),
        StatusCode::MISDIRECTED_REQUEST
    );
    let s = hub
        .enable_share(json!({"host": format!("https://{host}/")}))
        .await;
    assert_eq!(s["view_hosts"], json!([host]));
    // Recorded but public access is off: still refused (421).
    for p in [
        "/view/api/status",
        "/",
        "/api/status",
        "/v1/models",
        "/health",
    ] {
        assert_eq!(
            hub.with_host(p, host, &view).await.status(),
            StatusCode::MISDIRECTED_REQUEST,
            "{p} while public access is off"
        );
    }
    // Public access on (quick mode; cloudflared is not run in tests).
    hub.handle
        .state()
        .set_cloudflared_binary(Some(hub.dir.path().join("no-cloudflared")));
    let r = hub
        .post(
            "/api/users",
            json!({"username": "owner", "password": "owner-password-1", "role": "owner"}),
        )
        .await;
    assert_eq!(r.status(), 201);
    let r = hub.post("/api/public/quick", json!({})).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["tunnel"]["state"], "not_installed");

    for h in [host.to_string(), format!("{host}:443"), host.to_uppercase()] {
        // Static UI passes (404 here: no UI built in tests)…
        let r = hub.with_host("/", &h, &view).await;
        assert_ne!(r.status(), StatusCode::MISDIRECTED_REQUEST, "{h}");
        // …the viewer token does not, nor the admin token, nor /health.
        let r = hub.with_host("/view/api/status", &h, &view).await;
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "{h}");
    }
    let r = hub.with_host("/api/status", host, &hub.admin).await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = hub.with_host("/v1/models", host, &hub.key).await;
    assert_eq!(
        r.status(),
        StatusCode::UNAUTHORIZED,
        "owner key refused on public host"
    );
    let r = hub.with_host("/health", host, &view).await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    // Other names are still refused (DNS rebinding defence).
    let r = hub
        .with_host("/view/api/status", "evil.trycloudflare.com", &view)
        .await;
    assert_eq!(r.status(), StatusCode::MISDIRECTED_REQUEST);

    // NINEAIHUB_VIEW_HOSTS adds public names the same way (unique name: env is process-wide).
    std::env::set_var(
        hub_server::VIEW_HOSTS_ENV,
        format!("other.example, {env_host}"),
    );
    assert_eq!(
        hub.with_host("/api/status", env_host, &hub.admin)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );

    // Stop: the quick host is refused again right away.
    let r = hub.post("/api/public/stop", json!({})).await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        hub.with_host("/", host, &view).await.status(),
        StatusCode::MISDIRECTED_REQUEST
    );
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn viewer_requests_are_rate_limited_per_token() {
    let hub = hub().await;
    let view = hub.viewer_token().await;
    let mut limited = None;
    for i in 0..200 {
        let r = hub.view("/view/api/status", Some(&view)).await;
        if r.status() == StatusCode::TOO_MANY_REQUESTS {
            limited = Some((i, r));
            break;
        }
        assert_eq!(r.status(), 200);
    }
    let (n, r) = limited.expect("rate limited");
    assert!((120..=125).contains(&n), "burst size ~120, got {n}");
    assert!(r.headers().contains_key("retry-after"));
    // The admin API is not affected.
    assert_eq!(hub.get("/api/status").await.status(), 200);
    hub.handle.shutdown().await;

    // Failed attempts share their own bucket, so guessing is throttled too
    // and cannot exhaust a valid viewer's bucket.
    let hub = common::hub().await;
    let view = hub.viewer_token().await;
    let mut got_429 = false;
    for _ in 0..200 {
        let r = hub
            .view(
                "/view/api/status",
                Some("sk-hub-view-guessguessguessguessguessguess"),
            )
            .await;
        if r.status() == StatusCode::TOO_MANY_REQUESTS {
            got_429 = true;
            break;
        }
        assert_eq!(r.status(), 401);
    }
    assert!(got_429, "bad tokens are rate limited");
    assert_eq!(
        hub.view("/view/api/status", Some(&view)).await.status(),
        200
    );
    hub.handle.shutdown().await;
}

/// Collect SSE text from `/view/api/events` for `dur`.
async fn collect_events(hub: &Hub, token: &str, dur: Duration) -> String {
    let mut r = hub
        .http
        .get(hub.url("/view/api/events"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let mut out = String::new();
    let deadline = tokio::time::Instant::now() + dur;
    while let Ok(Ok(Some(chunk))) = tokio::time::timeout_at(deadline, r.chunk()).await {
        out.push_str(&String::from_utf8_lossy(&chunk));
    }
    out
}

#[tokio::test]
async fn viewer_responses_never_contain_secrets_or_content() {
    const PROVIDER_KEY: &str = "sk-provider-SECRETKEY0123456789abcdefXYZ";
    const CRED_PASS: &str = "basicAuthPassw0rdCANARY";
    const PROMPT: &str = "PROMPT-CANARY-7f3a";
    const REPLY: &str = "RESPONSE-CANARY-91bc";
    const UPSTREAM_ERR: &str = "UPSTREAM-ERROR-CANARY-55de";

    let hub = hub().await;
    let view = hub.viewer_token().await;

    let ok = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion(REPLY)))
        .mount(&ok)
        .await;
    let bad = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_json(json!({
            "error": {"message": format!("{UPSTREAM_ERR}: echo of '{PROMPT}'")}
        })))
        .mount(&bad)
        .await;

    let r = hub
        .post(
            "/api/providers/openai/accounts",
            json!({"label": "Work", "api_key": PROVIDER_KEY, "base_url": ok.uri()}),
        )
        .await;
    assert_eq!(r.status(), 201);
    let bad_url = bad
        .uri()
        .replace("http://", &format!("http://user:{CRED_PASS}@"));
    let r = hub
        .post(
            "/api/providers/deepseek/accounts",
            json!({"label": "Flaky", "api_key": PROVIDER_KEY, "base_url": bad_url}),
        )
        .await;
    assert_eq!(r.status(), 201);

    // Watch the live stream while traffic flows (health ticks every 5 s).
    let events = {
        let hub_ref = &hub;
        let watcher = collect_events(hub_ref, &view, Duration::from_millis(5600));
        let traffic = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let r = hub_ref
                .openai(json!({"model": "openai/gpt-6-luna",
                    "messages": [{"role": "user", "content": PROMPT}]}))
                .await;
            assert_eq!(r.status(), 200);
            assert!(r.text().await.unwrap().contains(REPLY));
            let model = hub_ref
                .get("/api/providers")
                .await
                .json::<Value>()
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == "deepseek")
                .and_then(|p| p["models"][0]["id"].as_str().map(str::to_string))
                .expect("deepseek model");
            let r = hub_ref
                .openai(json!({"model": format!("deepseek/{model}"),
                    "messages": [{"role": "user", "content": PROMPT}]}))
                .await;
            assert!(r.status().is_server_error(), "{}", r.status());
        };
        let (events, ()) = tokio::join!(watcher, traffic);
        events
    };
    assert!(events.contains("event: request"), "{events}");
    assert!(events.contains("event: flow"), "{events}");
    assert!(events.contains("event: health"), "{events}");

    // Sanity: the admin view does hold the sensitive bits we look for.
    let admin_rows = hub.logs(2).await;
    assert!(
        admin_rows
            .iter()
            .any(|r| r["error"].as_str().unwrap_or("").contains(UPSTREAM_ERR)),
        "{admin_rows:?}"
    );
    let admin_providers = hub.get("/api/providers").await.text().await.unwrap();
    assert!(admin_providers.contains(CRED_PASS));

    let mut all = events;
    for p in VIEW_ENDPOINTS {
        let r = hub.view(p, Some(&view)).await;
        assert_eq!(r.status(), 200, "{p}");
        all.push_str(&r.text().await.unwrap());
    }
    // The data is there…
    let rows: Value = hub
        .view("/view/api/requests", Some(&view))
        .await
        .json()
        .await
        .unwrap();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["account_id"].is_null()));
    let failed = rows.iter().find(|r| r["status"] != 200).unwrap();
    assert_eq!(failed["error"], hub_server_hidden_error());
    assert_eq!(failed["route_reason"], "");
    let provs: Value = hub
        .view("/view/api/providers", Some(&view))
        .await
        .json()
        .await
        .unwrap();
    let ids: Vec<&str> = provs
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2, "only providers with accounts: {ids:?}");
    assert!(all.contains("gpt-6-luna") && all.contains("Work"));

    // …but no secret or content is.
    let secrets = [
        hub.key.clone(),
        hub.admin.clone(),
        view.clone(),
        PROVIDER_KEY.into(),
        CRED_PASS.into(),
        PROMPT.into(),
        REPLY.into(),
        UPSTREAM_ERR.into(),
        ok.uri().trim_start_matches("http://").to_string(),
        bad.uri().trim_start_matches("http://").to_string(),
    ];
    for s in &secrets {
        assert!(!all.contains(s), "viewer output leaks {s}");
    }
    assert!(!all.contains("base_url\":\"http"), "no base URLs");
    assert!(!all.contains("last_error"), "no upstream error text");
    hub.handle.shutdown().await;
}

fn hub_server_hidden_error() -> &'static str {
    "request failed (details are hidden in view-only mode)"
}
