//! Remote access (ADR-008): auth matrix, accounts, sessions, CSRF, login
//! throttling, TOTP, hub-issued keys and their limits, audit log, Cloudflare
//! setup against a mock API, and secret-leak checks.

mod common;

use std::time::Duration;

use common::*;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const PUBLIC_HOST: &str = "hub.example.com";
const OWNER_PW: &str = "owner-password-1";
const USER_PW: &str = "user-password-1";

/// A browser session: cookie header value + CSRF token.
#[derive(Clone, Debug)]
struct Sess {
    cookie: String,
    csrf: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Via {
    Local,
    Public,
}

fn cookie_from(r: &reqwest::Response) -> Option<String> {
    r.headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|c| c.contains("9aihub_session=") && !c.contains("Max-Age=0"))
        .map(|c| c.split(';').next().unwrap().to_string())
}

impl Hub {
    fn req(&self, m: Method, p: &str, via: Via) -> reqwest::RequestBuilder {
        let rb = self.http.request(m, self.url(p));
        match via {
            Via::Local => rb,
            // What cloudflared sends: public Host, forwarding headers, from loopback.
            Via::Public => rb
                .header("host", PUBLIC_HOST)
                .header("cf-connecting-ip", "198.51.100.7")
                .header("x-forwarded-for", "198.51.100.7")
                .header("x-forwarded-proto", "https"),
        }
    }

    /// Turn public access on for `PUBLIC_HOST` directly (no Cloudflare calls).
    fn go_public(&self, allow_owner_key: bool) {
        let st = self.handle.state();
        st.set_cloudflared_binary(Some(self.dir.path().join("no-cloudflared")));
        let mut cfg = st.config.read().clone();
        cfg.public.enabled = true;
        cfg.public.hostname = Some(PUBLIC_HOST.into());
        cfg.public.allow_owner_key = allow_owner_key;
        st.save_config(cfg).unwrap();
    }

    async fn create_user(&self, name: &str, pw: &str, role: &str) -> Value {
        let r = self
            .post(
                "/api/users",
                json!({"username": name, "password": pw, "role": role}),
            )
            .await;
        assert_eq!(r.status(), 201, "create {name}");
        r.json().await.unwrap()
    }

    async fn login(&self, name: &str, pw: &str, via: Via) -> reqwest::Response {
        self.req(Method::POST, "/auth/login", via)
            .json(&json!({"username": name, "password": pw}))
            .send()
            .await
            .unwrap()
    }

    async fn session(&self, name: &str, pw: &str, via: Via) -> Sess {
        let r = self.login(name, pw, via).await;
        assert_eq!(r.status(), 200, "login {name}");
        let cookie = cookie_from(&r).expect("session cookie");
        let v: Value = r.json().await.unwrap();
        Sess {
            cookie,
            csrf: v["csrf"].as_str().unwrap().to_string(),
        }
    }

    fn with_session(
        &self,
        m: Method,
        p: &str,
        via: Via,
        s: &Sess,
        csrf: bool,
    ) -> reqwest::RequestBuilder {
        let rb = self.req(m, p, via).header("cookie", &s.cookie);
        if csrf {
            rb.header("x-csrf-token", &s.csrf)
        } else {
            rb
        }
    }

    async fn create_key(&self, body: Value) -> (String, String) {
        let r = self.post("/api/keys", body).await;
        assert_eq!(r.status(), 201, "create key");
        let v: Value = r.json().await.unwrap();
        (
            v["key"]["id"].as_str().unwrap().to_string(),
            v["token"].as_str().unwrap().to_string(),
        )
    }
}

async fn openai_upstream(hub: &Hub) -> MockServer {
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("hi")))
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;
    up
}

fn chat_body(model: &str) -> Value {
    json!({"model": model, "max_tokens": 16, "messages": [{"role": "user", "content": "hi"}]})
}

/// One `/v1` call in a given wire format with a given key.
async fn call(hub: &Hub, fmt: &str, key: &str, model: &str, via: Via) -> reqwest::Response {
    let p = match fmt {
        "anthropic" => "/v1/messages",
        "responses" => "/v1/responses",
        _ => "/v1/chat/completions",
    };
    let body = match fmt {
        "responses" => json!({"model": model, "input": "hi", "max_output_tokens": 16}),
        _ => chat_body(model),
    };
    hub.req(Method::POST, p, via)
        .bearer_auth(key)
        .json(&body)
        .send()
        .await
        .unwrap()
}

/// The error message in any of the three wire formats, checking the shape.
fn wire_error(fmt: &str, v: &Value) -> String {
    match fmt {
        "anthropic" => {
            assert_eq!(v["type"], "error", "{v}");
            v["error"]["message"].as_str().unwrap().to_string()
        }
        _ => {
            assert!(v["error"]["type"].is_string(), "{v}");
            v["error"]["message"].as_str().unwrap().to_string()
        }
    }
}

// ----------------------------------------------------------------- matrix

#[tokio::test]
async fn auth_matrix_local_vs_public() {
    let hub = hub().await;
    let _up = openai_upstream(&hub).await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    hub.create_user("bob", USER_PW, "user").await;
    let (_, hub_key) = hub
        .create_key(json!({"name": "bob-key", "user": "bob"}))
        .await;
    let viewer: Value = hub
        .post("/api/share", json!({}))
        .await
        .json()
        .await
        .unwrap();
    let viewer = viewer["token"].as_str().unwrap().to_string();
    hub.go_public(false);

    #[derive(Clone, Copy, Debug)]
    enum Cred {
        Anon,
        Basic,
        Owner,
        Admin,
        HubKey,
        ProxyKey,
        Viewer,
    }
    let creds = [
        Cred::Anon,
        Cred::Basic,
        Cred::Owner,
        Cred::Admin,
        Cred::HubKey,
        Cred::ProxyKey,
        Cred::Viewer,
    ];
    for via in [Via::Local, Via::Public] {
        let basic = hub.session("bob", USER_PW, via).await;
        let owner = hub.session("owner", OWNER_PW, via).await;
        for cred in creds {
            let apply = |rb: reqwest::RequestBuilder| match cred {
                Cred::Anon => rb,
                Cred::Basic => rb.header("cookie", &basic.cookie),
                Cred::Owner => rb.header("cookie", &owner.cookie),
                Cred::Admin => rb.bearer_auth(&hub.admin),
                Cred::HubKey => rb.bearer_auth(&hub_key),
                Cred::ProxyKey => rb.bearer_auth(&hub.key),
                Cred::Viewer => rb.bearer_auth(&viewer),
            };
            let st = |r: reqwest::Response| r.status().as_u16();
            let root = st(apply(hub.req(Method::GET, "/", via)).send().await.unwrap());
            let view = st(apply(hub.req(Method::GET, "/view/api/status", via))
                .send()
                .await
                .unwrap());
            let api = st(apply(hub.req(Method::GET, "/api/status", via))
                .send()
                .await
                .unwrap());
            let me = st(apply(hub.req(Method::GET, "/api/me/keys", via))
                .send()
                .await
                .unwrap());
            let v1 = st(apply(hub.req(Method::GET, "/v1/models", via))
                .send()
                .await
                .unwrap());
            let health = st(apply(hub.req(Method::GET, "/health", via))
                .send()
                .await
                .unwrap());
            let tag = format!("{via:?}/{cred:?}");
            // `/`: the static shell (404 = no UI built in tests) is never 401/403/421.
            assert!(![401, 403, 421].contains(&root), "{tag}: / -> {root}");
            let (want_view, want_api, want_me, want_v1, want_health) = match (via, cred) {
                (Via::Local, Cred::Anon) => (401, 401, 401, 401, 200),
                (Via::Local, Cred::Basic) => (401, 403, 200, 401, 200),
                (Via::Local, Cred::Owner) => (401, 200, 200, 401, 200),
                (Via::Local, Cred::Admin) => (401, 200, 400, 401, 200),
                (Via::Local, Cred::HubKey) => (401, 401, 401, 200, 200),
                (Via::Local, Cred::ProxyKey) => (401, 401, 401, 200, 200),
                (Via::Local, Cred::Viewer) => (200, 401, 401, 401, 200),
                (Via::Public, Cred::Anon) => (403, 401, 401, 401, 401),
                (Via::Public, Cred::Basic) => (403, 403, 200, 401, 401),
                (Via::Public, Cred::Owner) => (403, 200, 200, 401, 401),
                (Via::Public, Cred::Admin) => (403, 403, 403, 401, 401),
                // Any bearer token on the public /api is refused outright.
                (Via::Public, Cred::HubKey) => (403, 403, 403, 200, 401),
                (Via::Public, Cred::ProxyKey) => (403, 403, 403, 401, 401),
                (Via::Public, Cred::Viewer) => (403, 403, 403, 401, 401),
            };
            assert_eq!(
                (view, api, me, v1, health),
                (want_view, want_api, want_me, want_v1, want_health),
                "{tag}: (view, api, me, v1, health)"
            );
        }
    }
    // The owner can opt in to the proxy key on the public host.
    hub.go_public(true);
    let r = hub
        .req(Method::GET, "/v1/models", Via::Public)
        .bearer_auth(&hub.key)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn public_host_only_while_enabled() {
    let hub = hub().await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    let r = hub.login("owner", OWNER_PW, Via::Public).await;
    assert_eq!(r.status(), StatusCode::MISDIRECTED_REQUEST, "public off");
    hub.go_public(false);
    let s = hub.session("owner", OWNER_PW, Via::Public).await;
    let r = hub
        .with_session(Method::POST, "/api/public/stop", Via::Public, &s, true)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    // Off: the very next request on the public host is refused.
    let r = hub
        .with_session(Method::GET, "/api/status", Via::Public, &s, false)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::MISDIRECTED_REQUEST);
    hub.handle.shutdown().await;
}

// ------------------------------------------------------------ basic users

#[tokio::test]
async fn basic_user_cannot_call_any_write_admin_endpoint() {
    let hub = hub().await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    let bob = hub.create_user("bob", USER_PW, "user").await;
    let bob_id = bob["id"].as_str().unwrap();
    hub.go_public(false);
    let s = hub.session("bob", USER_PW, Via::Public).await;
    let writes: Vec<(Method, String)> = vec![
        (Method::POST, "/api/providers/openai/accounts".into()),
        (Method::PATCH, "/api/accounts/acc_x".into()),
        (Method::DELETE, "/api/accounts/acc_x".into()),
        (Method::POST, "/api/accounts/acc_x/test".into()),
        (Method::POST, "/api/custom-providers".into()),
        (Method::DELETE, "/api/custom-providers/x".into()),
        (Method::PUT, "/api/profiles".into()),
        (Method::PUT, "/api/settings".into()),
        (Method::POST, "/api/clients/claude-code/connect".into()),
        (Method::POST, "/api/clients/claude-code/disconnect".into()),
        (Method::POST, "/api/clients/claude-code/preview".into()),
        (Method::POST, "/api/share".into()),
        (Method::DELETE, "/api/share".into()),
        (Method::POST, "/api/users".into()),
        (Method::PATCH, format!("/api/users/{bob_id}")),
        (Method::DELETE, format!("/api/users/{bob_id}")),
        (Method::POST, format!("/api/users/{bob_id}/totp/setup")),
        (Method::POST, "/api/keys".into()),
        (Method::PATCH, "/api/keys/key_x".into()),
        (Method::DELETE, "/api/keys/key_x".into()),
        (Method::POST, "/api/public/setup".into()),
        (Method::POST, "/api/public/quick".into()),
        (Method::POST, "/api/public/start".into()),
        (Method::POST, "/api/public/stop".into()),
        (Method::PATCH, "/api/public".into()),
        (Method::POST, "/api/public/token".into()),
        (Method::DELETE, "/api/public/token".into()),
    ];
    for via in [Via::Public, Via::Local] {
        let s = if via == Via::Local {
            hub.session("bob", USER_PW, via).await
        } else {
            s.clone()
        };
        for (m, p) in &writes {
            let r = hub
                .with_session(m.clone(), p, via, &s, true)
                .json(&json!({"rotate": true, "username": "x", "password": "yyyyyyyyyyyy"}))
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::FORBIDDEN, "{via:?} {m} {p}");
        }
        // Reads of global data are refused too.
        for p in [
            "/api/status",
            "/api/settings",
            "/api/providers",
            "/api/requests",
            "/api/stats",
            "/api/users",
            "/api/keys",
            "/api/audit",
            "/api/public",
        ] {
            let r = hub
                .with_session(Method::GET, p, via, &s, false)
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::FORBIDDEN, "{via:?} GET {p}");
        }
    }
    // Their own data is fine.
    for p in ["/api/me", "/api/me/keys", "/api/me/usage", "/api/me/models"] {
        let r = hub
            .with_session(Method::GET, p, Via::Public, &s, false)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "{p}");
    }
    // Nothing changed.
    let users: Value = hub.get("/api/users").await.json().await.unwrap();
    assert_eq!(users.as_array().unwrap().len(), 2);
    hub.handle.shutdown().await;
}

// ------------------------------------------------------- login security

#[tokio::test]
async fn csrf_is_required_for_cookie_writes() {
    let hub = hub().await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    hub.go_public(false);
    let s = hub.session("owner", OWNER_PW, Via::Public).await;
    // The cookie is Secure + HttpOnly + SameSite=Strict + __Host- over HTTPS.
    let r = hub.login("owner", OWNER_PW, Via::Public).await;
    let sc = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(sc.starts_with("__Host-9aihub_session="), "{sc}");
    for attr in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"] {
        assert!(sc.contains(attr), "{sc} lacks {attr}");
    }
    let body = json!({"name": "k"});
    let no_csrf = hub
        .with_session(Method::POST, "/api/keys", Via::Public, &s, false)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(no_csrf.status(), 403);
    let wrong = hub
        .with_session(Method::POST, "/api/keys", Via::Public, &s, false)
        .header("x-csrf-token", "nope")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 403);
    let cross_origin = hub
        .with_session(Method::POST, "/api/keys", Via::Public, &s, true)
        .header("origin", "https://evil.example")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(cross_origin.status(), 403);
    let ok = hub
        .with_session(Method::POST, "/api/keys", Via::Public, &s, true)
        .header("origin", format!("https://{PUBLIC_HOST}"))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 201);
    // Logout needs it too, and ends the session.
    let r = hub
        .with_session(Method::POST, "/auth/logout", Via::Public, &s, false)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    let r = hub
        .with_session(Method::POST, "/auth/logout", Via::Public, &s, true)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    let r = hub
        .with_session(Method::GET, "/auth/session", Via::Public, &s, false)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn login_rate_limit_and_lockout() {
    let hub = hub().await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    hub.create_user("bob", USER_PW, "user").await;
    // Per-account lockout with backoff: 5 bad passwords lock the account,
    // and then even the right password is refused until it expires.
    for i in 0..4 {
        let r = hub.login("bob", "wrong-password", Via::Local).await;
        assert_eq!(r.status(), 401, "attempt {i}");
    }
    let r = hub.login("bob", "wrong-password", Via::Local).await;
    assert_eq!(r.status(), 429);
    let retry: u64 = r.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((25..=31).contains(&retry), "{retry}");
    let r = hub.login("bob", USER_PW, Via::Local).await;
    assert_eq!(r.status(), 429, "locked even with the right password");
    let users: Value = hub.get("/api/users").await.json().await.unwrap();
    let bob = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "bob")
        .unwrap();
    assert!(bob["locked_until_ms"].as_i64().unwrap() > 0);
    // The owner can unlock.
    let r = hub
        .send_json(
            Method::PATCH,
            &format!("/api/users/{}", bob["id"].as_str().unwrap()),
            json!({"unlock": true}),
        )
        .await;
    assert_eq!(r.status(), 200);
    // Per-IP bucket (burst 10): unknown users are throttled too. 6 attempts
    // were used above from 127.0.0.1; distinct public IPs have their own.
    let mut statuses = Vec::new();
    for _ in 0..12 {
        let r = hub
            .http
            .post(hub.url("/auth/login"))
            .header("cf-connecting-ip", "203.0.113.50")
            .json(&json!({"username": "nobody", "password": "whatever-123"}))
            .send()
            .await
            .unwrap();
        statuses.push(r.status().as_u16());
    }
    assert_eq!(
        statuses.iter().filter(|s| **s == 401).count(),
        10,
        "{statuses:?}"
    );
    assert_eq!(
        statuses.iter().filter(|s| **s == 429).count(),
        2,
        "{statuses:?}"
    );
    // Another address is not affected.
    let r = hub.login("bob", USER_PW, Via::Local).await;
    assert_ne!(r.status(), 429);
    // Failed logins are audited with the client IP.
    let audit: Value = hub.get("/api/audit?limit=500").await.json().await.unwrap();
    let rows = audit.as_array().unwrap();
    assert!(rows
        .iter()
        .any(|e| e["action"] == "login.failed" && e["ip"] == "203.0.113.50" && e["ok"] == false));
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn totp_login_flow() {
    let hub = hub().await;
    let owner = hub.create_user("owner", OWNER_PW, "owner").await;
    let id = owner["id"].as_str().unwrap();
    // Enrol via the owner endpoints (admin token, as the desktop app does).
    let r = hub
        .post(&format!("/api/users/{id}/totp/setup"), json!({}))
        .await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    let secret = v["secret"].as_str().unwrap().to_string();
    assert!(v["uri"]
        .as_str()
        .unwrap()
        .starts_with("otpauth://totp/9AIHub:owner?secret="));
    let code_at = |t: i64| {
        let raw = hub_server::crypto::base32_decode(&secret).unwrap();
        format!("{:06}", hub_server::crypto::hotp(&raw, (t / 30) as u64))
    };
    let now = || jiff::Timestamp::now().as_second();
    let r = hub
        .post(
            &format!("/api/users/{id}/totp/enable"),
            json!({"code": "000000"}),
        )
        .await;
    assert_eq!(r.status(), 400, "wrong code");
    let r = hub
        .post(
            &format!("/api/users/{id}/totp/enable"),
            json!({"code": code_at(now())}),
        )
        .await;
    assert_eq!(r.status(), 200);
    // The seed is in the secret store, not in SQLite or any response.
    let db = std::fs::read(hub.dir.path().join("9aihub.db")).unwrap();
    assert!(!String::from_utf8_lossy(&db).contains(&secret));

    // Password step → challenge, no cookie yet.
    let r = hub.login("owner", OWNER_PW, Via::Local).await;
    assert_eq!(r.status(), 200);
    assert!(cookie_from(&r).is_none());
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["totp_required"], true);
    let challenge = v["challenge"].as_str().unwrap().to_string();
    let step = |code: String| {
        hub.http
            .post(hub.url("/auth/login/totp"))
            .json(&json!({"challenge": challenge, "code": code}))
            .send()
    };
    assert_eq!(step("123456".into()).await.unwrap().status(), 401);
    // The code used at enrolment is spent (replay); the next step works.
    let next = code_at(now() + 30);
    let r = step(next.clone()).await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(cookie_from(&r).is_some());
    // Replaying the same code with a new challenge fails.
    let v: Value = hub
        .login("owner", OWNER_PW, Via::Local)
        .await
        .json()
        .await
        .unwrap();
    let r = hub
        .http
        .post(hub.url("/auth/login/totp"))
        .json(&json!({"challenge": v["challenge"], "code": next}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401, "replay");
    // A challenge dies after 5 wrong codes.
    let v: Value = hub
        .login("owner", OWNER_PW, Via::Local)
        .await
        .json()
        .await
        .unwrap();
    let ch = v["challenge"].as_str().unwrap().to_string();
    for i in 0..5 {
        // Distinct client addresses: this checks the per-challenge limit,
        // not the per-IP bucket.
        hub.http
            .post(hub.url("/auth/login/totp"))
            .header("cf-connecting-ip", format!("203.0.113.{}", 100 + i))
            .json(&json!({"challenge": ch, "code": "000001"}))
            .send()
            .await
            .unwrap();
    }
    let r = hub
        .http
        .post(hub.url("/auth/login/totp"))
        .header("cf-connecting-ip", "203.0.113.120")
        .json(&json!({"challenge": ch, "code": code_at(now() + 60)}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn sessions_end_on_disable_and_password_reset() {
    let hub = hub().await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    let bob = hub.create_user("bob", USER_PW, "user").await;
    let id = bob["id"].as_str().unwrap();
    let s = hub.session("bob", USER_PW, Via::Local).await;
    let me = || {
        hub.with_session(Method::GET, "/api/me", Via::Local, &s, false)
            .send()
    };
    assert_eq!(me().await.unwrap().status(), 200);
    hub.send_json(
        Method::PATCH,
        &format!("/api/users/{id}"),
        json!({"disabled": true}),
    )
    .await;
    assert_eq!(me().await.unwrap().status(), 401);
    assert_eq!(hub.login("bob", USER_PW, Via::Local).await.status(), 403);
    hub.send_json(
        Method::PATCH,
        &format!("/api/users/{id}"),
        json!({"disabled": false}),
    )
    .await;
    let s2 = hub.session("bob", USER_PW, Via::Local).await;
    hub.send_json(
        Method::PATCH,
        &format!("/api/users/{id}"),
        json!({"password": "brand-new-password"}),
    )
    .await;
    let r = hub
        .with_session(Method::GET, "/api/me", Via::Local, &s2, false)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    // The owner cannot be disabled or deleted.
    let owner_id = hub.handle.state().store.owner().unwrap().unwrap().id;
    let r = hub
        .send_json(
            Method::PATCH,
            &format!("/api/users/{owner_id}"),
            json!({"disabled": true}),
        )
        .await;
    assert_eq!(r.status(), 400);
    let r = hub
        .send_json(Method::DELETE, &format!("/api/users/{owner_id}"), json!({}))
        .await;
    assert_eq!(r.status(), 400);
    // Deleting a user deletes their keys.
    let (_, tok) = hub.create_key(json!({"name": "b", "user": "bob"})).await;
    assert_eq!(
        hub.send_json(Method::DELETE, &format!("/api/users/{id}"), json!({}))
            .await
            .status(),
        204
    );
    let r = call(&hub, "openai", &tok, "hub/balanced", Via::Local).await;
    assert_eq!(r.status(), 401);
    hub.handle.shutdown().await;
}

// ------------------------------------------------------------- key limits

#[tokio::test]
async fn key_limits_in_every_wire_format() {
    let hub = hub().await;
    let up = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(openai_completion("hi")))
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;
    let model = "openai/gpt-6-luna";

    for fmt in ["openai", "anthropic", "responses"] {
        // Model allowlist → 403.
        let (_, k) = hub
            .create_key(json!({"name": format!("models-{fmt}"), "models": ["hub/*"]}))
            .await;
        let r = call(&hub, fmt, &k, model, Via::Local).await;
        assert_eq!(r.status(), 403, "{fmt} model");
        let msg = wire_error(fmt, &r.json().await.unwrap());
        assert!(
            msg.contains("not allowed") && msg.contains("hub/*"),
            "{msg}"
        );

        // RPM → 429 with Retry-After.
        let (_, k) = hub
            .create_key(json!({"name": format!("rpm-{fmt}"), "rpm": 1}))
            .await;
        assert_eq!(
            call(&hub, fmt, &k, model, Via::Local).await.status(),
            200,
            "{fmt}"
        );
        let r = call(&hub, fmt, &k, model, Via::Local).await;
        assert_eq!(r.status(), 429, "{fmt} rpm");
        assert!(r.headers().contains_key("retry-after"));
        let msg = wire_error(fmt, &r.json().await.unwrap());
        assert!(
            msg.contains("requests per minute") && msg.contains("resets in"),
            "{msg}"
        );

        // Daily tokens: the reservation alone (input + 16 max tokens) exceeds 10.
        let (_, k) = hub
            .create_key(json!({"name": format!("day-{fmt}"), "daily_tokens": 10}))
            .await;
        let r = call(&hub, fmt, &k, model, Via::Local).await;
        assert_eq!(r.status(), 429, "{fmt} daily");
        let retry: i64 = r.headers()["retry-after"]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(retry > 0 && retry <= 86_400 + 3600, "{retry}");
        let msg = wire_error(fmt, &r.json().await.unwrap());
        assert!(
            msg.contains("daily token limit of 10 tokens") && msg.contains("resets at"),
            "{msg}"
        );

        // Monthly tokens.
        let (_, k) = hub
            .create_key(json!({"name": format!("month-{fmt}"), "monthly_tokens": 5}))
            .await;
        let r = call(&hub, fmt, &k, model, Via::Local).await;
        assert_eq!(r.status(), 429, "{fmt} monthly");
        let msg = wire_error(fmt, &r.json().await.unwrap());
        assert!(msg.contains("monthly token limit"), "{msg}");

        // Cost caps: the first request spends (> $0), the next one is refused.
        for (field, label) in [
            ("daily_usd", "daily cost cap"),
            ("monthly_usd", "monthly cost cap"),
        ] {
            let (_, k) = hub
                .create_key(json!({"name": format!("{field}-{fmt}"), field: 0.000001}))
                .await;
            assert_eq!(call(&hub, fmt, &k, model, Via::Local).await.status(), 200);
            // Settled synchronously at the end of the request.
            let r = call(&hub, fmt, &k, model, Via::Local).await;
            assert_eq!(r.status(), 429, "{fmt} {field}");
            let msg = wire_error(fmt, &r.json().await.unwrap());
            assert!(msg.contains(label), "{msg}");
        }

        // Expiry → 403.
        let (id, k) = hub.create_key(json!({"name": format!("exp-{fmt}")})).await;
        hub.handle
            .state()
            .store
            .update_key(&id, "exp", &Default::default(), Some(1))
            .unwrap();
        let r = call(&hub, fmt, &k, model, Via::Local).await;
        assert_eq!(r.status(), 403, "{fmt} expired");
        assert!(wire_error(fmt, &r.json().await.unwrap()).contains("expired"));

        // Revoke → 403 on the very next request.
        let (id, k) = hub.create_key(json!({"name": format!("rev-{fmt}")})).await;
        assert_eq!(call(&hub, fmt, &k, model, Via::Local).await.status(), 200);
        let r = hub
            .send_json(Method::DELETE, &format!("/api/keys/{id}"), json!({}))
            .await;
        assert_eq!(r.status(), 200);
        let r = call(&hub, fmt, &k, model, Via::Local).await;
        assert_eq!(r.status(), 403, "{fmt} revoked");
        assert!(wire_error(fmt, &r.json().await.unwrap()).contains("revoked"));
    }
    // Requests are attributed to keys, and Usage can be filtered by key.
    let logs = hub.logs(5).await;
    let some_key = logs
        .iter()
        .find_map(|l| l["key_id"].as_str())
        .unwrap()
        .to_string();
    let only: Value = hub
        .get(&format!("/api/requests?key_id={some_key}"))
        .await
        .json()
        .await
        .unwrap();
    assert!(only
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l["key_id"] == some_key.as_str()));
    let by_key: Value = hub
        .get("/api/usage/keys?range=today")
        .await
        .json()
        .await
        .unwrap();
    let rows = by_key["rows"].as_array().unwrap();
    assert!(rows.len() >= 21, "every key listed");
    assert!(rows[0]["usage"]["requests"].as_u64().unwrap() >= 1);
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn concurrent_requests_cannot_overshoot_a_token_limit() {
    let hub = hub().await;
    let up = MockServer::start().await;
    // Slow upstream so that every request is in flight at the same time.
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(openai_completion("hi"))
                .set_delay(Duration::from_millis(300)),
        )
        .mount(&up)
        .await;
    hub.add_account("openai", "a", &up).await;
    // Each request reserves ~1 input + 16 output tokens and really uses 17.
    let limit = 100u64;
    let (id, k) = hub
        .create_key(json!({"name": "burst", "daily_tokens": limit}))
        .await;
    let mut tasks = Vec::new();
    for _ in 0..30 {
        let http = hub.http.clone();
        let url = hub.url("/v1/chat/completions");
        let k = k.clone();
        tasks.push(tokio::spawn(async move {
            http.post(url)
                .bearer_auth(&k)
                .json(&chat_body("openai/gpt-6-luna"))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16()
        }));
    }
    let mut ok = 0;
    for t in tasks {
        if t.await.unwrap() == 200 {
            ok += 1;
        }
    }
    // Without reservations all 30 would pass (510 tokens). With them, only as
    // many as fit the limit by estimate.
    assert!((1..=6).contains(&ok), "{ok} succeeded");
    // Real usage stays within one request's estimate error of the limit.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let keys: Value = hub.get("/api/keys").await.json().await.unwrap();
    let row = keys
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap();
    let used = row["usage"]["today"]["input_tokens"].as_u64().unwrap()
        + row["usage"]["today"]["output_tokens"].as_u64().unwrap();
    assert!(used <= limit + 17, "used {used}");
    assert_eq!(row["live"]["reserved_tokens"], 0, "reservations released");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn browser_chat_uses_a_session_and_one_of_the_users_keys() {
    let hub = hub().await;
    let _up = openai_upstream(&hub).await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    hub.create_user("bob", USER_PW, "user").await;
    hub.create_user("eve", USER_PW, "user").await;
    let (bob_key, _) = hub.create_key(json!({"name": "bob", "user": "bob"})).await;
    hub.go_public(false);
    let bob = hub.session("bob", USER_PW, Via::Public).await;
    let eve = hub.session("eve", USER_PW, Via::Public).await;
    let send = |s: &Sess, key: &str, csrf: bool| {
        hub.with_session(Method::POST, "/v1/chat/completions", Via::Public, s, csrf)
            .header("x-9aihub-key-id", key)
            .json(&chat_body("openai/gpt-6-luna"))
            .send()
    };
    let r = send(&bob, &bob_key, true).await.unwrap();
    assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
    assert_eq!(
        send(&bob, &bob_key, false).await.unwrap().status(),
        403,
        "csrf"
    );
    assert_eq!(
        send(&eve, &bob_key, true).await.unwrap().status(),
        403,
        "not eve's key"
    );
    // Bob sees his usage; the request row is attributed to his key.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let v: Value = hub
        .with_session(Method::GET, "/api/me/usage", Via::Public, &bob, false)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["total"]["requests"], 1);
    assert_eq!(v["recent"][0]["key_id"], bob_key);
    let v: Value = hub
        .with_session(Method::GET, "/api/me/keys", Via::Public, &eve, false)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v.as_array().unwrap().len(), 0, "eve sees no keys");
    hub.handle.shutdown().await;
}

// ------------------------------------------------------------------ audit

#[tokio::test]
async fn audit_log_records_remote_actions_with_trusted_ip() {
    let hub = hub().await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    hub.go_public(false);
    let s = hub.session("owner", OWNER_PW, Via::Public).await;
    let r = hub
        .with_session(Method::POST, "/api/keys", Via::Public, &s, true)
        .json(&json!({"name": "remote"}))
        .send()
        .await
        .unwrap();
    let id = r.json::<Value>().await.unwrap()["key"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    hub.with_session(
        Method::DELETE,
        &format!("/api/keys/{id}"),
        Via::Public,
        &s,
        true,
    )
    .send()
    .await
    .unwrap();
    hub.with_session(Method::POST, "/api/users", Via::Public, &s, true)
        .json(&json!({"username": "carol", "password": USER_PW}))
        .send()
        .await
        .unwrap();
    hub.with_session(Method::PUT, "/api/settings", Via::Public, &s, true)
        .json(
            &hub.get("/api/settings")
                .await
                .json::<Value>()
                .await
                .unwrap(),
        )
        .send()
        .await
        .unwrap();
    hub.with_session(Method::POST, "/api/public/stop", Via::Public, &s, true)
        .send()
        .await
        .unwrap();
    let v: Value = hub.get("/api/audit").await.json().await.unwrap();
    let rows = v.as_array().unwrap();
    let has = |action: &str| {
        rows.iter().any(|e| {
            e["action"] == action && e["actor"] == "owner:owner" && e["ip"] == "198.51.100.7"
        })
    };
    for a in [
        "login",
        "key.create",
        "key.revoke",
        "user.create",
        "config.settings",
        "public.off",
    ] {
        assert!(has(a), "missing {a}: {rows:#?}");
    }
    // Local admin-token actions are audited with the loopback IP; a spoofed
    // CF-Connecting-IP from a non-loopback peer is ignored (unit test:
    // auth::tests::client_ip_trusts_cf_header_only_from_loopback).
    hub.post("/api/keys", json!({"name": "local"})).await;
    let v: Value = hub.get("/api/audit?limit=1").await.json().await.unwrap();
    assert_eq!(v[0]["actor"], "admin-token");
    assert_eq!(v[0]["ip"], "127.0.0.1");
    hub.handle.shutdown().await;
}

// ------------------------------------------------------------- cloudflare

async fn mock_cloudflare(token: &str) -> MockServer {
    let cf = MockServer::start().await;
    let ok = |result: Value| {
        ResponseTemplate::new(200)
            .set_body_json(json!({"success": true, "errors": [], "messages": [], "result": result}))
    };
    let bearer = format!("Bearer {token}");
    let auth = || wiremock::matchers::header("authorization", bearer.as_str());
    Mock::given(method("GET"))
        .and(path("/zones"))
        .and(auth())
        .respond_with(ok(json!([{"id": "zone1", "name": "example.com",
                                  "account": {"id": "acct1", "name": "Me"}}])))
        .mount(&cf)
        .await;
    Mock::given(method("GET"))
        .and(path("/zones"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "success": false, "errors": [{"code": 9109, "message": "Invalid access token"}],
            "messages": [], "result": null})))
        .mount(&cf)
        .await;
    Mock::given(method("POST"))
        .and(path("/accounts/acct1/cfd_tunnel"))
        .and(auth())
        .respond_with(ok(json!({"id": "tun-123", "name": "x"})))
        .expect(1)
        .mount(&cf)
        .await;
    Mock::given(method("PUT"))
        .and(path("/accounts/acct1/cfd_tunnel/tun-123/configurations"))
        .and(auth())
        .respond_with(ok(json!({})))
        .expect(1)
        .mount(&cf)
        .await;
    Mock::given(method("POST"))
        .and(path("/zones/zone1/dns_records"))
        .and(auth())
        .respond_with(ok(json!({"id": "dns-9"})))
        .expect(1)
        .mount(&cf)
        .await;
    Mock::given(method("GET"))
        .and(path("/accounts/acct1/cfd_tunnel/tun-123/token"))
        .and(auth())
        .respond_with(ok(json!("eyJ0dW5uZWwtdG9rZW4tc2VjcmV0In0")))
        .mount(&cf)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/zones/zone1/dns_records/dns-9"))
        .respond_with(ok(json!({"id": "dns-9"})))
        .expect(1)
        .mount(&cf)
        .await;
    Mock::given(method("DELETE"))
        .and(path_regex(
            "^/accounts/acct1/cfd_tunnel/tun-123(/connections)?$",
        ))
        .respond_with(ok(json!({})))
        .expect(2)
        .mount(&cf)
        .await;
    cf
}

// The fake `cloudflared` is a /bin/sh script, so this test only runs on Unix.
#[cfg(unix)]
#[tokio::test]
async fn cloudflare_setup_and_teardown_against_mock_api() {
    let hub = hub().await;
    let token = "cf-api-token-abcdefghijklmnopqrstuvwxyz0123";
    let cf = mock_cloudflare(token).await;
    let st = hub.handle.state();
    st.set_cloudflare_api_base(Some(cf.uri()));
    // A fake cloudflared that records its environment and stays up.
    let bin = hub.dir.path().join("cloudflared");
    let envfile = hub.dir.path().join("cf-env");
    std::fs::write(
        &bin,
        format!(
            "#!/bin/sh\necho \"$@\" > {0}.args\necho \"$TUNNEL_TOKEN\" > {0}\necho 'INF Registered tunnel connection' >&2\nexec sleep 30\n",
            envfile.display()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    st.set_cloudflared_binary(Some(bin));

    let s: Value = hub.get("/api/public").await.json().await.unwrap();
    assert_eq!(s["enabled"], false, "off by default");
    // A bad token is rejected and not stored.
    let r = hub.post("/api/public/token", json!({"token": "bad"})).await;
    assert_eq!(r.status(), 400);
    let r = hub.post("/api/public/token", json!({"token": token})).await;
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["zones"][0]["name"], "example.com");
    // Setup needs an owner.
    let r = hub
        .post(
            "/api/public/setup",
            json!({"zone_id": "zone1", "subdomain": "hub"}),
        )
        .await;
    assert_eq!(r.status(), 409);
    let r = hub
        .post(
            "/api/public/setup",
            json!({"zone_id": "zone1", "subdomain": "hub",
                   "owner": {"username": "owner", "password": OWNER_PW}}),
        )
        .await;
    let body = r.text().await.unwrap();
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["enabled"], true, "{body}");
    assert_eq!(v["hostname"], "hub.example.com");
    assert_eq!(v["tunnel_id"], "tun-123");
    assert_eq!(v["has_api_token"], true);
    assert!(
        !body.contains(token) && !body.contains("eyJ0dW5uZWwt"),
        "{body}"
    );
    // The ingress points at this hub; DNS is a proxied CNAME to the tunnel.
    let reqs = cf.received_requests().await.unwrap();
    let find = |m: &str, p: &str| {
        reqs.iter()
            .find(|r| r.method.as_str() == m && r.url.path() == p)
            .map(|r| serde_json::from_slice::<Value>(&r.body).unwrap())
            .unwrap()
    };
    let tunnel = find("POST", "/accounts/acct1/cfd_tunnel");
    assert_eq!(tunnel["config_src"], "cloudflare");
    let ingress = find("PUT", "/accounts/acct1/cfd_tunnel/tun-123/configurations");
    assert_eq!(
        ingress["config"]["ingress"][0]["hostname"],
        "hub.example.com"
    );
    assert_eq!(
        ingress["config"]["ingress"][0]["service"],
        format!("http://127.0.0.1:{}", hub.handle.addr.port())
    );
    assert_eq!(
        ingress["config"]["ingress"][1]["service"],
        "http_status:404"
    );
    let dns = find("POST", "/zones/zone1/dns_records");
    assert_eq!(dns["type"], "CNAME");
    assert_eq!(dns["name"], "hub.example.com");
    assert_eq!(dns["content"], "tun-123.cfargotunnel.com");
    assert_eq!(dns["proxied"], true);
    // cloudflared got the token through the environment, not argv.
    let mut running = false;
    for _ in 0..50 {
        if std::fs::read_to_string(&envfile).is_ok()
            && hub.handle.state().tunnel_status().state == "running"
        {
            running = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(running, "{:?}", hub.handle.state().tunnel_status());
    assert_eq!(
        std::fs::read_to_string(&envfile).unwrap().trim(),
        "eyJ0dW5uZWwtdG9rZW4tc2VjcmV0In0"
    );
    let args = std::fs::read_to_string(format!("{}.args", envfile.display())).unwrap();
    assert!(!args.contains("eyJ0") && args.contains("run"), "{args}");
    // Neither token is in config.toml.
    let cfg = std::fs::read_to_string(hub.dir.path().join("config.toml")).unwrap();
    assert!(!cfg.contains(token) && !cfg.contains("eyJ0dW5uZWwt"));
    assert!(cfg.contains("hub.example.com"));

    // Stop + teardown deletes DNS and tunnel; the token can be removed.
    let r = hub
        .post("/api/public/stop", json!({"teardown": true}))
        .await;
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["enabled"], false);
    assert_eq!(v["teardown_errors"], json!([]));
    assert_eq!(v["tunnel"]["state"], "stopped");
    assert!(v["tunnel_id"].is_null() && v["hostname"].is_null());
    let r = hub
        .send_json(Method::DELETE, "/api/public/token", json!({}))
        .await;
    assert_eq!(r.json::<Value>().await.unwrap()["has_api_token"], false);
    cf.verify().await;
    hub.handle.shutdown().await;
}

// The fake `cloudflared` is a /bin/sh script, so this test only runs on Unix.
#[cfg(unix)]
#[tokio::test]
async fn quick_tunnel_records_its_host() {
    let hub = hub().await;
    hub.create_user("owner", OWNER_PW, "owner").await;
    let bin = hub.dir.path().join("cloudflared");
    std::fs::write(
        &bin,
        "#!/bin/sh\necho 'INF |  https://quiet-lamp-river.trycloudflare.com  |' >&2\nexec sleep 30\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    hub.handle.state().set_cloudflared_binary(Some(bin));
    let r = hub.post("/api/public/quick", json!({})).await;
    assert_eq!(r.status(), 200);
    let mut url = None;
    for _ in 0..50 {
        let s = hub.handle.state().tunnel_status();
        if s.state == "running" {
            url = s.url;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        url.as_deref(),
        Some("https://quiet-lamp-river.trycloudflare.com")
    );
    // The quick host now needs a login (owner session works there).
    let r = hub
        .http
        .post(hub.url("/auth/login"))
        .header("host", "quiet-lamp-river.trycloudflare.com")
        .header("x-forwarded-proto", "https")
        .json(&json!({"username": "owner", "password": OWNER_PW}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r = hub.post("/api/public/stop", json!({})).await;
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["quick_hosts"], json!([]));
    hub.handle.shutdown().await;
}

// --------------------------------------------------------------- leaks

#[tokio::test]
async fn no_api_response_leaks_hashes_or_tokens() {
    let hub = hub().await;
    let _up = openai_upstream(&hub).await;
    let token = "cf-api-token-abcdefghijklmnopqrstuvwxyz0123";
    let cf = mock_cloudflare(token).await;
    let st = hub.handle.state();
    st.set_cloudflare_api_base(Some(cf.uri()));
    st.set_cloudflared_binary(Some(hub.dir.path().join("no-cloudflared")));
    hub.create_user("owner", OWNER_PW, "owner").await;
    let bob = hub.create_user("bob", USER_PW, "user").await;
    let (key_id, key) = hub.create_key(json!({"name": "k", "user": "bob"})).await;
    let r = call(&hub, "openai", &key, "openai/gpt-6-luna", Via::Local).await;
    assert_eq!(
        r.status(),
        200,
        "{:?} {:?}",
        r.headers().clone(),
        r.text().await.unwrap()
    );
    hub.post(
        "/api/public/setup",
        json!({"zone_id": "zone1", "subdomain": "hub", "token": token}),
    )
    .await;
    // Collect secrets from storage.
    let bob_id = bob["id"].as_str().unwrap();
    let pw_hash = st.store.password_hash(bob_id).unwrap();
    let key_hash = hub_server::crypto::sha256_hex(&key);
    let tunnel_token = st
        .secrets
        .get(hub_server::TUNNEL_TOKEN_ID)
        .unwrap()
        .unwrap();
    let s = hub.session("bob", USER_PW, Via::Local).await;
    let session_token = s.cookie.split('=').nth(1).unwrap().to_string();
    let secrets = [
        pw_hash.as_str(),
        "$argon2id$",
        key_hash.as_str(),
        key.as_str(),
        token,
        tunnel_token.as_str(),
        session_token.as_str(),
        hub_server::crypto::sha256_hex(&session_token).leak(),
    ];
    let mut bodies = Vec::new();
    for p in [
        "/api/status",
        "/api/users",
        "/api/keys",
        "/api/audit",
        "/api/public",
        "/api/settings",
        "/api/requests?limit=50",
        &format!("/api/keys?user_id={bob_id}"),
    ] {
        bodies.push((p.to_string(), hub.get(p).await.text().await.unwrap()));
    }
    for p in [
        "/api/me",
        "/api/me/keys",
        "/api/me/usage",
        "/api/me/models",
        "/auth/session",
    ] {
        let r = hub
            .with_session(Method::GET, p, Via::Local, &s, false)
            .send()
            .await
            .unwrap();
        bodies.push((p.to_string(), r.text().await.unwrap()));
    }
    let r = hub
        .send_json(
            Method::PATCH,
            &format!("/api/keys/{key_id}"),
            json!({"rpm": 5}),
        )
        .await;
    bodies.push(("PATCH key".into(), r.text().await.unwrap()));
    let r = hub
        .send_json(
            Method::PATCH,
            &format!("/api/users/{bob_id}"),
            json!({"unlock": true}),
        )
        .await;
    bodies.push(("PATCH user".into(), r.text().await.unwrap()));
    for (p, b) in &bodies {
        for sec in secrets {
            assert!(
                !b.contains(sec),
                "{p} leaks a secret ({}…)",
                &sec[..6.min(sec.len())]
            );
        }
    }
    let r = hub
        .post("/api/public/stop", json!({"teardown": true}))
        .await;
    assert_eq!(r.status(), 200);
    hub.handle.shutdown().await;
}
