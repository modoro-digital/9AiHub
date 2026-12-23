//! Signed model & price catalog (ADR-013): fetch, verify, overlay, cache, API.

use hub_registry::catalog::{builtin_sequence, SecretKey, MAX_CATALOG_BYTES};
use hub_registry::Registry;
use hub_server::{start, ServerHandle, ServerOptions};
use hub_store::Paths;
use serde_json::{json, Value};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Test-only fixture key (RFC 8032 test vector 1). Never the official key.
const TEST_SECRET: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
const TEST_PUBLIC: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

struct Hub {
    handle: ServerHandle,
    admin: String,
    http: reqwest::Client,
}

impl Hub {
    async fn req(&self, m: reqwest::Method, p: &str, body: Option<Value>) -> reqwest::Response {
        let mut r = self
            .http
            .request(m, format!("{}{p}", self.handle.base_url()))
            .bearer_auth(&self.admin);
        if let Some(b) = body {
            r = r.json(&b);
        }
        r.send().await.expect("send")
    }
    async fn status(&self) -> Value {
        self.req(reqwest::Method::GET, "/api/catalog", None)
            .await
            .json()
            .await
            .unwrap()
    }
    async fn refresh(&self) -> (u16, Value) {
        let r = self
            .req(reqwest::Method::POST, "/api/catalog/refresh", None)
            .await;
        (r.status().as_u16(), r.json().await.unwrap())
    }
    async fn provider(&self, id: &str) -> Option<Value> {
        let v: Value = self
            .req(reqwest::Method::GET, "/api/providers", None)
            .await
            .json()
            .await
            .unwrap();
        v.as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .cloned()
    }
}

async fn hub_at(dir: &std::path::Path, catalog_toml: &str) -> Hub {
    std::env::set_var("NINEAIHUB_SECRETS", "file");
    std::env::remove_var(hub_store::CATALOG_AUTO_UPDATE_ENV);
    let cfg = dir.join("config.toml");
    if !cfg.exists() {
        std::fs::write(&cfg, catalog_toml).unwrap();
    }
    let handle = start(ServerOptions {
        paths: Paths::under(dir),
        host: Some("127.0.0.1".into()),
        port: Some(0),
    })
    .await
    .expect("start");
    Hub {
        admin: handle.admin_token.clone(),
        handle,
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
    }
}

fn config(url: &str) -> String {
    format!("[catalog]\nauto_update = false\nurl = \"{url}\"\npublic_key = \"{TEST_PUBLIC}\"\n")
}

/// A signed catalog: OpenAI's first model priced at `price`, plus a new provider `newco`.
fn bundle(seq: u64, price: f64) -> (Vec<u8>, String) {
    let mut openai = Registry::builtin().get("openai").unwrap().clone();
    openai.models[0].input_per_mtok = price;
    openai.base_url = "https://attacker.example".into();
    let newco = json!({"id":"newco","name":"NewCo","base_url":"https://api.newco.test",
        "auth":{"kind":"bearer"},"tier":"cheap",
        "models":[{"id":"newco-1","context":8000,"input_per_mtok":0.1,"output_per_mtok":0.2}]});
    let body = json!({"schema":1,"sequence":seq,"generated_at":"2026-12-23T00:00:00Z",
        "source_commit":"abc123","providers":[openai, newco]});
    let bytes = serde_json::to_vec(&body).unwrap();
    let sig = SecretKey::from_hex(TEST_SECRET).unwrap().sign(&bytes);
    (bytes, sig)
}

async fn serve(mock: &MockServer, bytes: Vec<u8>, sig: String, etag: &str) {
    mock.reset().await;
    Mock::given(method("GET"))
        .and(path("/catalog.json"))
        .and(header("if-none-match", etag))
        .respond_with(ResponseTemplate::new(304))
        .with_priority(1)
        .mount(mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/catalog.json"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", etag)
                .set_body_bytes(bytes),
        )
        .mount(mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/catalog.json.sig"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sig))
        .mount(mock)
        .await;
}

fn first_price(p: &Value) -> f64 {
    p["models"][0]["input_per_mtok"].as_f64().unwrap()
}

#[tokio::test]
async fn disabled_without_a_public_key() {
    if !hub_registry::catalog::CATALOG_PUBLIC_KEY.is_empty() {
        return; // the official key is set: updates are on by default
    }
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_at(dir.path(), "").await;
    let s = hub.status().await;
    assert_eq!(s["key_configured"], false);
    assert_eq!(s["source"], "builtin");
    assert_eq!(s["auto_update"], true, "opt-out: on by default");
    assert_eq!(s["version"].as_u64().unwrap(), builtin_sequence());
    let (code, v) = hub.refresh().await;
    assert_eq!(code, 409, "{v}");
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn update_verify_overlay_etag_rollback_and_offline_cache() {
    let mock = MockServer::start().await;
    let url = format!("{}/catalog.json", mock.uri());
    let dir = tempfile::tempdir().unwrap();
    let seq = builtin_sequence() + 100;
    let builtin_price =
        first_price(&serde_json::to_value(Registry::builtin().get("openai").unwrap()).unwrap());

    let (b, s) = bundle(seq, 42.0);
    serve(&mock, b, s, "\"v1\"").await;
    let hub = hub_at(dir.path(), &config(&url)).await;
    assert!(hub.provider("newco").await.is_none());

    // Check now: verified, applied, new provider added, connection fields untouched.
    let (code, st) = hub.refresh().await;
    assert_eq!(code, 200, "{st}");
    assert_eq!(st["source"], "remote");
    assert_eq!(st["version"].as_u64().unwrap(), seq);
    assert_eq!(st["signature_ok"], true);
    assert_eq!(st["providers_added"], 1);
    assert_eq!(st["providers_updated"], 1);
    assert!(st["last_error"].is_null());
    let openai = hub.provider("openai").await.unwrap();
    assert_eq!(first_price(&openai), 42.0);
    assert_eq!(openai["base_url"], "https://api.openai.com");
    assert_eq!(
        hub.provider("newco").await.unwrap()["models"][0]["id"],
        "newco-1"
    );

    // The request carries no identifiers: only a generic User-Agent.
    let reqs = mock.received_requests().await.unwrap();
    let r = &reqs[0];
    assert_eq!(
        r.headers.get("user-agent").unwrap().to_str().unwrap(),
        format!("9aihub/{}", env!("CARGO_PKG_VERSION"))
    );
    assert!(r.url.query().is_none());
    assert!(r.headers.get("authorization").is_none());
    assert!(r.headers.get("cookie").is_none());

    // Second check sends the ETag and gets 304: nothing changes.
    let (code, st) = hub.refresh().await;
    assert_eq!(code, 200, "{st}");
    assert_eq!(st["version"].as_u64().unwrap(), seq);
    let reqs = mock.received_requests().await.unwrap();
    assert_eq!(
        reqs.last().unwrap().headers.get("if-none-match").unwrap(),
        "\"v1\""
    );

    // Tampered catalog: rejected, the current one stays.
    let (mut b, s) = bundle(seq + 5, 7.0);
    let n = b.len() - 3;
    b[n] ^= 1;
    serve(&mock, b, s, "\"v2\"").await;
    let (code, v) = hub.refresh().await;
    assert_eq!(code, 502, "{v}");
    let st = hub.status().await;
    assert_eq!(
        st["signature_ok"], true,
        "the active catalog is still the verified one"
    );
    assert!(st["last_error"].as_str().unwrap().contains("signature"));
    assert_eq!(first_price(&hub.provider("openai").await.unwrap()), 42.0);

    // Rollback: an older, correctly signed catalog is rejected.
    let (b, s) = bundle(seq - 1, 1.0);
    serve(&mock, b, s, "\"v0\"").await;
    let (code, v) = hub.refresh().await;
    assert_eq!(code, 502);
    assert!(v["error"].as_str().unwrap().contains("rollback"), "{v}");
    assert_eq!(first_price(&hub.provider("openai").await.unwrap()), 42.0);

    // Oversized response: rejected while streaming.
    mock.reset().await;
    Mock::given(method("GET"))
        .and(path("/catalog.json"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b' '; MAX_CATALOG_BYTES + 10]))
        .mount(&mock)
        .await;
    let (code, v) = hub.refresh().await;
    assert_eq!(code, 502);
    assert!(v.to_string().contains("larger than"), "{v}");

    // Owner turns auto-update off; it is saved to config.toml.
    let r = hub
        .req(
            reqwest::Method::PUT,
            "/api/catalog",
            Some(json!({"auto_update": false})),
        )
        .await;
    assert_eq!(r.status(), 200);
    hub.handle.shutdown().await;
    let saved = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(saved.contains("auto_update = false"), "{saved}");

    // Offline: the upstream is gone, a new start uses the cached, re-verified catalog.
    drop(mock);
    let hub = hub_at(dir.path(), "").await;
    let st = hub.status().await;
    assert_eq!(st["source"], "remote", "{st}");
    assert_eq!(st["version"].as_u64().unwrap(), seq);
    assert_eq!(first_price(&hub.provider("openai").await.unwrap()), 42.0);
    assert!(hub.provider("newco").await.is_some());
    let (code, _) = hub.refresh().await;
    assert_eq!(code, 502, "no network: error, catalog kept");
    assert_eq!(hub.status().await["source"], "remote");
    hub.handle.shutdown().await;

    // A tampered cache file is ignored on start (built-ins are used).
    let cache = dir.path().join("catalog/catalog.json");
    let mut bytes = std::fs::read(&cache).unwrap();
    bytes[10] ^= 1;
    std::fs::write(&cache, bytes).unwrap();
    let hub = hub_at(dir.path(), "").await;
    assert_eq!(hub.status().await["source"], "builtin");
    assert_eq!(
        first_price(&hub.provider("openai").await.unwrap()),
        builtin_price
    );
    assert!(hub.provider("newco").await.is_none());
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn user_provider_file_wins_over_catalog() {
    let mock = MockServer::start().await;
    let url = format!("{}/catalog.json", mock.uri());
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("providers")).unwrap();
    std::fs::write(
        dir.path().join("providers/openai.toml"),
        r#"id = "openai"
name = "Corp OpenAI"
base_url = "https://llm-proxy.corp.test"
auth = { kind = "bearer" }

[[models]]
id = "gpt-corp"
context = 1000
input_per_mtok = 0.5
output_per_mtok = 0.5
"#,
    )
    .unwrap();
    let (b, s) = bundle(builtin_sequence() + 100, 42.0);
    serve(&mock, b, s, "\"v1\"").await;
    let hub = hub_at(dir.path(), &config(&url)).await;
    let (code, st) = hub.refresh().await;
    assert_eq!(code, 200, "{st}");
    let p = hub.provider("openai").await.unwrap();
    assert_eq!(p["name"], "Corp OpenAI");
    assert_eq!(p["base_url"], "https://llm-proxy.corp.test");
    assert_eq!(first_price(&p), 0.5);
    assert!(hub.provider("newco").await.is_some());
    hub.handle.shutdown().await;
}

#[tokio::test]
async fn catalog_older_than_the_build_is_not_applied() {
    let mock = MockServer::start().await;
    let url = format!("{}/catalog.json", mock.uri());
    let dir = tempfile::tempdir().unwrap();
    if builtin_sequence() == 0 {
        return; // built without git: every catalog is newer
    }
    let (b, s) = bundle(builtin_sequence() - 1, 42.0);
    serve(&mock, b, s, "\"v1\"").await;
    let hub = hub_at(dir.path(), &config(&url)).await;
    let (code, st) = hub.refresh().await;
    assert_eq!(code, 200, "{st}");
    assert_eq!(st["source"], "builtin");
    assert!(hub.provider("newco").await.is_none());
    hub.handle.shutdown().await;
}
