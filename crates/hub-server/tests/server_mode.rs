//! Server mode (ADR-010): every request is public, whatever its peer, headers
//! or Host; local-only features are refused; secrets are encrypted at rest.

use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use hub_server::{start_with_server, ServerHandle, ServerOptions};
use hub_store::{Paths, ServerConfig, UserRole};

const HOST: &str = "hub.example.com";
const OWNER_PW: &str = "owner-password-1";
const USER_PW: &str = "user-password-1";
/// Same value in every test of this binary (env vars are process-wide).
const SECRETS_KEY: &str = "4f3c2a1b0e9d8c7b6a5f4e3d2c1b0a99887766554433221100ffeeddccbbaa00";

struct Srv {
    handle: ServerHandle,
    dir: tempfile::TempDir,
    base: String,
    http: reqwest::Client,
}

async fn server() -> Srv {
    std::env::set_var(hub_store::SECRETS_KEY_ENV, SECRETS_KEY);
    let dir = tempfile::tempdir().unwrap();
    let cfg = ServerConfig {
        enabled: true,
        public_url: Some(format!("https://{HOST}")),
        trusted_proxies: vec![],
        ..Default::default()
    };
    let handle = start_with_server(
        ServerOptions {
            paths: Paths::under(dir.path()),
            host: Some("127.0.0.1".into()),
            port: Some(0),
        },
        Some(cfg),
    )
    .await
    .expect("start in server mode");
    let base = handle.base_url();
    Srv {
        handle,
        dir,
        base,
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
    }
}

/// How a request reaches the hub.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Via {
    /// Loopback, no forwarding headers, loopback Host: what a reverse proxy
    /// that adds no headers would look like. Still public in server mode.
    Direct,
    /// Caddy/nginx: public Host + forwarding headers.
    Proxy,
}

#[derive(Clone, Debug)]
struct Sess {
    cookie: String,
    csrf: String,
}

impl Srv {
    fn req(&self, m: Method, p: &str, via: Via) -> reqwest::RequestBuilder {
        let rb = self.http.request(m, format!("{}{p}", self.base));
        match via {
            Via::Direct => rb,
            Via::Proxy => rb
                .header("host", HOST)
                .header("x-forwarded-for", "198.51.100.7")
                .header("x-forwarded-proto", "https"),
        }
    }

    async fn login(&self, user: &str, pw: &str, via: Via) -> Sess {
        let r = self
            .req(Method::POST, "/auth/login", via)
            .json(&json!({"username": user, "password": pw}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "login {user}");
        let set = r
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|c| c.contains("9aihub_session="))
            .expect("cookie")
            .to_string();
        // Behind a TLS proxy the cookie is always __Host- + Secure, even for a
        // request that reached the hub without any forwarding header.
        assert!(set.starts_with("__Host-9aihub_session="), "{set}");
        assert!(set.contains("Secure") && set.contains("HttpOnly"), "{set}");
        let v: Value = r.json().await.unwrap();
        Sess {
            cookie: set.split(';').next().unwrap().to_string(),
            csrf: v["csrf"].as_str().unwrap().to_string(),
        }
    }

    fn as_session(&self, m: Method, p: &str, via: Via, s: &Sess) -> reqwest::RequestBuilder {
        self.req(m, p, via)
            .header("cookie", &s.cookie)
            .header("x-csrf-token", &s.csrf)
    }
}

#[tokio::test]
async fn server_mode_auth_matrix() {
    let srv = server().await;
    let st = srv.handle.state().clone();
    assert!(st.server_mode().is_some());
    hub_server::create_user(&st.store, "owner", OWNER_PW, UserRole::Owner).unwrap();
    hub_server::create_user(&st.store, "bob", USER_PW, UserRole::User).unwrap();
    let owner = srv.login("owner", OWNER_PW, Via::Proxy).await;

    // The owner manages the hub through the public host with a session.
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "c1", "object": "chat.completion", "created": 1, "model": "gpt-6-luna",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "hi"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 3, "completion_tokens": 1, "total_tokens": 4}
        })))
        .mount(&up)
        .await;
    let r = srv
        .as_session(Method::POST, "/api/providers/openai/accounts", Via::Proxy, &owner)
        .json(&json!({"label": "company", "api_key": "sk-company-PROVIDER-KEY", "base_url": up.uri()}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let body = r.text().await.unwrap();
    assert!(
        !body.contains("PROVIDER-KEY"),
        "provider key echoed: {body}"
    );
    let r = srv
        .as_session(Method::POST, "/api/keys", Via::Proxy, &owner)
        .json(&json!({"name": "bob-laptop", "user": "bob"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let hub_key = r.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    // Provider keys are encrypted at rest.
    let text = std::fs::read_to_string(srv.dir.path().join("secrets.json")).unwrap();
    assert!(!text.contains("PROVIDER-KEY"));
    assert!(st.secrets.is_encrypted());

    let admin = srv.handle.admin_token.clone();
    let proxy_key = srv.handle.api_key.clone();

    #[derive(Clone, Copy, Debug)]
    enum Cred {
        Anon,
        Basic,
        Owner,
        Admin,
        HubKey,
        ProxyKey,
    }
    for via in [Via::Direct, Via::Proxy] {
        let basic = srv.login("bob", USER_PW, via).await;
        for cred in [
            Cred::Anon,
            Cred::Basic,
            Cred::Owner,
            Cred::Admin,
            Cred::HubKey,
            Cred::ProxyKey,
        ] {
            let apply = |rb: reqwest::RequestBuilder| match cred {
                Cred::Anon => rb,
                Cred::Basic => rb.header("cookie", &basic.cookie),
                Cred::Owner => rb.header("cookie", &owner.cookie),
                Cred::Admin => rb.bearer_auth(&admin),
                Cred::HubKey => rb.bearer_auth(&hub_key),
                Cred::ProxyKey => rb.bearer_auth(&proxy_key),
            };
            let get = |p: &'static str| {
                let rb = apply(srv.req(Method::GET, p, via));
                async move { rb.send().await.unwrap().status().as_u16() }
            };
            let tag = format!("{via:?}/{cred:?}");
            let root = get("/").await;
            assert!(![401, 403, 421].contains(&root), "{tag}: / -> {root}");
            let session = get("/auth/session").await;
            assert!(
                ![403, 421].contains(&session),
                "{tag}: /auth/session -> {session}"
            );
            let (api, me, v1) = match cred {
                Cred::Anon => (401, 401, 401),
                Cred::Basic => (403, 200, 401),
                Cred::Owner => (200, 200, 401),
                // The static admin token never works in server mode, not even from loopback.
                Cred::Admin => (403, 403, 401),
                Cred::HubKey => (403, 403, 200),
                // The owner's local proxy key is refused publicly (default).
                Cred::ProxyKey => (403, 403, 401),
            };
            assert_eq!(get("/api/status").await, api, "{tag}: /api/status");
            assert_eq!(get("/api/me/keys").await, me, "{tag}: /api/me/keys");
            assert_eq!(get("/v1/models").await, v1, "{tag}: /v1/models");
            assert_eq!(get("/view/api/status").await, 403, "{tag}: /view");
            // Liveness only for a direct loopback probe (container healthcheck).
            let want_health = if via == Via::Direct { 200 } else { 401 };
            assert_eq!(get("/health").await, want_health, "{tag}: /health");
            // Anonymous callers get 401 on the local-only endpoints too.
            if matches!(cred, Cred::Anon) {
                assert_eq!(get("/api/bridges").await, 401, "{tag}");
            }
        }

        // A basic user cannot reach any admin endpoint, read or write.
        for (m, p) in [
            (Method::GET, "/api/providers"),
            (Method::GET, "/api/users"),
            (Method::GET, "/api/keys"),
            (Method::GET, "/api/audit"),
            (Method::GET, "/api/settings"),
            (Method::GET, "/api/requests"),
            (Method::GET, "/api/bridges"),
            (Method::POST, "/api/keys"),
            (Method::POST, "/api/users"),
            (Method::PUT, "/api/profiles"),
            (Method::PUT, "/api/settings"),
            (Method::PATCH, "/api/public"),
            (Method::DELETE, "/api/accounts/x"),
        ] {
            let r = srv
                .as_session(m.clone(), p, via, &basic)
                .json(&json!({}))
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 403, "{via:?} basic {m} {p}");
        }
    }

    // Owner session: CLI Bridge and other local-only features are refused.
    for (m, p, want) in [
        (Method::GET, "/api/bridges", 403),
        (Method::PATCH, "/api/bridges/claude-cli", 403),
        (Method::POST, "/api/bridges/claude-cli/test", 403),
        (Method::POST, "/api/public/quick", 409),
        (Method::POST, "/api/public/setup", 409),
        (Method::POST, "/api/public/token", 409),
        (Method::POST, "/api/public/start", 409),
        (Method::POST, "/api/share", 409),
        (Method::POST, "/api/clients/claude-code/connect", 409),
    ] {
        let r = srv
            .as_session(m.clone(), p, Via::Proxy, &owner)
            .json(&json!({"enabled": true}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), want, "owner {m} {p}");
    }

    // A hub key works end to end through the proxy.
    let r = srv
        .req(Method::POST, "/v1/chat/completions", Via::Proxy)
        .bearer_auth(&hub_key)
        .json(
            &json!({"model": "openai/gpt-6-luna", "messages": [{"role": "user", "content": "hi"}]}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);

    // Status tells the dashboard it is in server mode.
    let v: Value = srv
        .req(Method::GET, "/api/status", Via::Proxy)
        .header("cookie", &owner.cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["server_mode"], true);
    assert_eq!(v["public_url"], format!("https://{HOST}"));
    assert_eq!(v["base_url"], format!("https://{HOST}"));
    assert_eq!(v["secrets_backend"], "encrypted-file");

    // Other host names are still refused (DNS rebinding).
    let r = srv
        .http
        .get(format!("{}/", srv.base))
        .header("host", "evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::MISDIRECTED_REQUEST);

    // The owner can opt in to the proxy key on the public host.
    let r = srv
        .as_session(Method::PATCH, "/api/public", Via::Proxy, &owner)
        .json(&json!({"allow_owner_key": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r = srv
        .req(Method::GET, "/v1/models", Via::Proxy)
        .bearer_auth(&proxy_key)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);

    // Audit IPs: X-Forwarded-For from the loopback proxy is used.
    let v: Value = srv
        .req(Method::GET, "/api/audit", Via::Proxy)
        .header("cookie", &owner.cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rows = v
        .as_array()
        .cloned()
        .or_else(|| v["entries"].as_array().cloned())
        .unwrap_or_default();
    assert!(
        rows.iter().any(|e| e["ip"] == "198.51.100.7"),
        "no audit entry with the forwarded client IP: {v}"
    );
    srv.handle.shutdown().await;
}

#[tokio::test]
async fn server_mode_has_no_bridge_accounts() {
    let srv = server().await;
    let st = srv.handle.state().clone();
    let mut cfg = st.config.read().clone();
    for id in ["claude-cli", "codex-cli", "gemini-cli"] {
        cfg.bridges.insert(
            id.into(),
            hub_bridge::BridgeSettings {
                enabled: true,
                ..Default::default()
            },
        );
    }
    st.save_config(cfg).unwrap();
    st.reload_accounts();
    assert!(
        !st.accounts().iter().any(|a| a.id.starts_with("bridge:")),
        "bridge accounts in server mode"
    );
    // The same config outside server mode does offer them (sanity check).
    st.set_server_mode(None);
    let had = st.accounts().iter().any(|a| a.id.starts_with("bridge:"));
    assert!(had, "bridges should exist outside server mode");
    srv.handle.shutdown().await;
}

#[tokio::test]
async fn rejects_insecure_public_url() {
    std::env::set_var(hub_store::SECRETS_KEY_ENV, SECRETS_KEY);
    let dir = tempfile::tempdir().unwrap();
    let err = start_with_server(
        ServerOptions {
            paths: Paths::under(dir.path()),
            host: Some("127.0.0.1".into()),
            port: Some(0),
        },
        Some(ServerConfig {
            enabled: true,
            public_url: Some("http://hub.example.com".into()),
            trusted_proxies: vec![],
            ..Default::default()
        }),
    )
    .await
    .err()
    .expect("plain http public URL must be refused");
    assert!(format!("{err:#}").contains("https"), "{err:#}");
}

#[tokio::test]
async fn hub_free_skips_trial_only_providers_unless_opted_in() {
    let srv = server().await;
    let st = srv.handle.state().clone();
    hub_server::create_user(&st.store, "owner", OWNER_PW, UserRole::Owner).unwrap();
    let owner = srv.login("owner", OWNER_PW, Via::Proxy).await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "c1", "object": "chat.completion", "created": 1, "model": "m",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "free"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 3, "completion_tokens": 1, "total_tokens": 4}
        })))
        .mount(&up)
        .await;
    for p in ["nvidia", "cohere", "groq"] {
        let r = srv
            .as_session(
                Method::POST,
                &format!("/api/providers/{p}/accounts"),
                Via::Proxy,
                &owner,
            )
            .json(&json!({"label": p, "api_key": format!("key-{p}"), "base_url": up.uri()}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 201, "{p}");
    }
    let provs: Value = srv
        .as_session(Method::GET, "/api/providers", Via::Proxy, &owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let find = |id: &str| {
        provs
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .cloned()
            .unwrap()
    };
    assert!(find("nvidia")["free_profile_excluded"]
        .as_str()
        .unwrap()
        .contains("NVIDIA API Catalog trial terms"));
    assert!(find("cohere")["free_profile_excluded"].is_string());
    assert!(find("groq").get("free_profile_excluded").is_none());

    // hub/free uses only the non-trial provider, and the route reason says why.
    let plan = st
        .router
        .plan(
            &hub_router::RouteRequest {
                model: "hub/free".into(),
                ..Default::default()
            },
            std::time::Instant::now(),
        )
        .unwrap();
    assert!(plan.iter().all(|a| a.provider == "groq"), "{plan:?}");
    assert!(plan[0].reason.contains("nvidia/"));

    // The admin can opt back in.
    let mut mode = (*st.server_mode().unwrap()).clone();
    mode.free_include_trial_providers = true;
    st.set_server_mode(Some(mode));
    assert!(st.router.free_exclusion("nvidia").is_none());
    let plan = st
        .router
        .plan(
            &hub_router::RouteRequest {
                model: "hub/free".into(),
                ..Default::default()
            },
            std::time::Instant::now(),
        )
        .unwrap();
    assert_eq!(plan[0].provider, "nvidia");
    // Outside server mode nothing is excluded.
    st.set_server_mode(None);
    assert!(st.router.free_exclusion("cohere").is_none());
    srv.handle.shutdown().await;
}
