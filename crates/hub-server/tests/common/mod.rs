//! Shared helpers for hub-server integration tests.
#![allow(dead_code)]

use hub_server::{start, ServerHandle, ServerOptions};
use hub_store::Paths;
use serde_json::{json, Value};
use wiremock::MockServer;

pub struct Hub {
    pub handle: ServerHandle,
    pub dir: tempfile::TempDir,
    pub base: String,
    /// Proxy key (`/v1/*`).
    pub key: String,
    /// Admin token (`/api/*`).
    pub admin: String,
    pub http: reqwest::Client,
}

pub async fn hub() -> Hub {
    // Never touch the developer's real keychain from tests.
    std::env::set_var("NINEAIHUB_SECRETS", "file");
    // Never reach the real catalog from tests (ADR-013).
    std::env::set_var("NINEAIHUB_CATALOG_AUTO_UPDATE", "0");
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = Paths::under(dir.path());
    let handle = start(ServerOptions {
        paths,
        host: Some("127.0.0.1".into()),
        port: Some(0),
    })
    .await
    .expect("start");
    let base = handle.base_url();
    let key = handle.api_key.clone();
    let admin = handle.admin_token.clone();
    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    Hub {
        handle,
        dir,
        base,
        key,
        admin,
        http,
    }
}

impl Hub {
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub async fn get(&self, path: &str) -> reqwest::Response {
        self.http
            .get(self.url(path))
            .bearer_auth(&self.admin)
            .send()
            .await
            .expect("send")
    }

    /// GET a proxy route with the proxy key.
    pub async fn get_proxy(&self, path: &str) -> reqwest::Response {
        self.http
            .get(self.url(path))
            .bearer_auth(&self.key)
            .send()
            .await
            .expect("send")
    }

    pub async fn send_json(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Value,
    ) -> reqwest::Response {
        self.http
            .request(method, self.url(path))
            .bearer_auth(&self.admin)
            .json(&body)
            .send()
            .await
            .expect("send")
    }

    pub async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        self.send_json(reqwest::Method::POST, path, body).await
    }

    /// Add an account whose base_url points at `mock`. Returns the account id.
    pub async fn add_account(&self, provider: &str, label: &str, mock: &MockServer) -> String {
        let r = self
            .post(
                &format!("/api/providers/{provider}/accounts"),
                json!({"label": label, "api_key": format!("key-{label}"), "base_url": mock.uri()}),
            )
            .await;
        assert_eq!(r.status(), 201, "add account");
        let v: Value = r.json().await.expect("json");
        // Accounts with equal created_at_ms are ordered by id; keep creation order stable.
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        v["id"].as_str().expect("id").to_string()
    }

    pub async fn set_profiles(&self, doc: Value) -> reqwest::Response {
        self.send_json(reqwest::Method::PUT, "/api/profiles", doc)
            .await
    }

    /// Latest request logs (waits briefly for the async DB write).
    pub async fn logs(&self, at_least: usize) -> Vec<Value> {
        for _ in 0..50 {
            let v: Value = self
                .get("/api/requests?limit=50")
                .await
                .json()
                .await
                .expect("json");
            let rows = v.as_array().cloned().unwrap_or_default();
            if rows.len() >= at_least {
                return rows;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("expected at least {at_least} request logs");
    }

    pub async fn anthropic(&self, body: Value) -> reqwest::Response {
        self.http
            .post(self.url("/v1/messages"))
            .header("x-api-key", &self.key)
            .header("anthropic-version", "2023-06-01")
            .header("user-agent", "claude-cli/2.0.0 (external, cli)")
            .json(&body)
            .send()
            .await
            .expect("send")
    }

    pub async fn openai(&self, body: Value) -> reqwest::Response {
        self.http
            .post(self.url("/v1/chat/completions"))
            .bearer_auth(&self.key)
            .json(&body)
            .send()
            .await
            .expect("send")
    }
}

pub fn openai_completion(text: &str) -> Value {
    json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "created": 1,
        "model": "gpt-6-luna",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 12, "completion_tokens": 5, "total_tokens": 17}
    })
}

pub fn anthropic_message(text: &str) -> Value {
    json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "model": "claude-haiku-5-5",
        "content": [{"type": "text", "text": text}],
        "stop_reason": "end_turn",
        "stop_sequence": null,
        "usage": {"input_tokens": 10, "output_tokens": 3}
    })
}

pub fn openai_stream() -> String {
    let chunk = |delta: Value, finish: Value| {
        format!(
            "data: {}\n\n",
            json!({"id": "c1", "object": "chat.completion.chunk", "created": 1, "model": "gpt-6-luna",
                   "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
        )
    };
    let mut s = String::new();
    s += &chunk(json!({"role": "assistant", "content": ""}), Value::Null);
    s += &chunk(json!({"content": "Hel"}), Value::Null);
    s += &chunk(json!({"content": "lo"}), Value::Null);
    s += &chunk(json!({}), json!("stop"));
    s += &format!(
        "data: {}\n\n",
        json!({"id": "c1", "object": "chat.completion.chunk", "created": 1, "model": "gpt-6-luna", "choices": [],
               "usage": {"prompt_tokens": 12, "completion_tokens": 2, "total_tokens": 14}})
    );
    s += "data: [DONE]\n\n";
    s
}

pub fn anthropic_tool_stream() -> String {
    let ev = |name: &str, data: Value| format!("event: {name}\ndata: {data}\n\n");
    let mut s = String::new();
    s += &ev(
        "message_start",
        json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant", "model": "claude-haiku-5-5", "content": [], "stop_reason": null, "usage": {"input_tokens": 20, "output_tokens": 1}}}),
    );
    s += &ev(
        "content_block_start",
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
    );
    s += &ev(
        "content_block_delta",
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Let me check."}}),
    );
    s += &ev(
        "content_block_stop",
        json!({"type": "content_block_stop", "index": 0}),
    );
    s += &ev(
        "content_block_start",
        json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {}}}),
    );
    s += &ev(
        "content_block_delta",
        json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "{\"city\":"}}),
    );
    s += &ev(
        "content_block_delta",
        json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "\"Paris\"}"}}),
    );
    s += &ev(
        "content_block_stop",
        json!({"type": "content_block_stop", "index": 1}),
    );
    s += &ev(
        "message_delta",
        json!({"type": "message_delta", "delta": {"stop_reason": "tool_use", "stop_sequence": null}, "usage": {"output_tokens": 15}}),
    );
    s += &ev("message_stop", json!({"type": "message_stop"}));
    s
}

/// Parse an SSE body into (event, data) pairs.
pub fn sse_events(body: &str) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    for block in body.split("\n\n") {
        let mut event = None;
        let mut data = Vec::new();
        for line in block.lines() {
            if let Some(v) = line.strip_prefix("event:") {
                event = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("data:") {
                data.push(v.trim_start().to_string());
            }
        }
        if !data.is_empty() {
            out.push((event, data.join("\n")));
        }
    }
    out
}

/// One step of a [`scripted_upstream`] response.
#[derive(Clone)]
pub enum Step {
    /// Write these bytes to the socket.
    Send(Vec<u8>),
    /// Wait before the next step.
    Sleep(std::time::Duration),
}

/// A raw HTTP/1.1 upstream that answers every request with `status`, headers
/// for `content_type` and `Connection: close`, then runs `steps` and closes the
/// socket (so the body ends exactly where the script ends, possibly mid-stream).
/// With `chunked`, the body uses chunked encoding and an abrupt close is a
/// transport error rather than a clean EOF. Returns the base URL.
pub async fn scripted_upstream(content_type: &str, chunked: bool, steps: Vec<Step>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let content_type = content_type.to_string();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let _ = sock.set_nodelay(true);
            let steps = steps.clone();
            let content_type = content_type.clone();
            tokio::spawn(async move {
                // Read the request head and body (Content-Length).
                let mut buf = Vec::new();
                let mut tmp = [0u8; 8192];
                let body_start = loop {
                    let n = match sock.read(&mut tmp).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break p + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..body_start]).to_ascii_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                while buf.len() < body_start + len {
                    match sock.read(&mut tmp).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                let te = if chunked {
                    "transfer-encoding: chunked\r\n"
                } else {
                    ""
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\n{te}connection: close\r\n\r\n"
                );
                if sock.write_all(head.as_bytes()).await.is_err() {
                    return;
                }
                for step in steps {
                    match step {
                        Step::Send(bytes) => {
                            let out = if chunked {
                                let mut v = format!("{:x}\r\n", bytes.len()).into_bytes();
                                v.extend_from_slice(&bytes);
                                v.extend_from_slice(b"\r\n");
                                v
                            } else {
                                bytes
                            };
                            if sock.write_all(&out).await.is_err() {
                                return;
                            }
                            let _ = sock.flush().await;
                        }
                        Step::Sleep(d) => tokio::time::sleep(d).await,
                    }
                }
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

impl Hub {
    /// Add an account whose base_url is `base`. Returns the account id.
    pub async fn add_account_url(&self, provider: &str, label: &str, base: &str) -> String {
        let r = self
            .post(
                &format!("/api/providers/{provider}/accounts"),
                json!({"label": label, "api_key": format!("key-{label}"), "base_url": base}),
            )
            .await;
        assert_eq!(r.status(), 201, "add account");
        let v: Value = r.json().await.expect("json");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        v["id"].as_str().expect("id").to_string()
    }

    /// Health entry for an account from `/api/providers`.
    pub async fn health(&self, account_id: &str) -> Value {
        let v: Value = self.get("/api/providers").await.json().await.expect("json");
        v.as_array()
            .expect("array")
            .iter()
            .flat_map(|p| p["accounts"].as_array().cloned().unwrap_or_default())
            .find(|a| a["id"] == account_id)
            .map(|a| a["health"].clone())
            .expect("account")
    }
}

/// An OpenAI SSE chunk with `delta` and `finish_reason`.
pub fn openai_chunk(delta: Value, finish: Value) -> String {
    format!(
        "data: {}\n\n",
        json!({"id": "c1", "object": "chat.completion.chunk", "created": 1, "model": "gpt-6-luna",
               "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
    )
}

/// An Anthropic SSE event.
pub fn anthropic_event(name: &str, data: Value) -> String {
    format!("event: {name}\ndata: {data}\n\n")
}
