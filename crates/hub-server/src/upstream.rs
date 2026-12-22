//! Building and sending upstream provider requests.

use std::time::Duration;

use axum::http::HeaderMap;
use hub_ir::WireFormat;
use hub_registry::{AuthKind, Provider};
use hub_store::Account;
use serde_json::Value;

/// Max bytes read from an upstream error body.
pub const ERROR_BODY_CAP: usize = 64 * 1024;

/// Everything needed to call one upstream.
pub struct Target<'a> {
    pub provider: &'a Provider,
    pub account: &'a Account,
    pub secret: Option<&'a str>,
}

impl Target<'_> {
    pub fn base_url(&self) -> String {
        self.account
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.provider.base_url)
            .trim_end_matches('/')
            .to_string()
    }
}

/// Upstream endpoint URL for `model`.
pub fn url(wire: WireFormat, base: &str, model: &str, stream: bool) -> String {
    let base = base.trim_end_matches('/');
    // Users often paste base URLs that already include the version segment.
    let v1 = if base.ends_with("/v1") {
        base.to_string()
    } else {
        format!("{base}/v1")
    };
    match wire {
        WireFormat::OpenaiChat => format!("{v1}/chat/completions"),
        WireFormat::AnthropicMessages => format!("{v1}/messages"),
        // Client-only format (the registry rejects it for providers).
        WireFormat::OpenaiResponses => format!("{v1}/responses"),
        WireFormat::Gemini => {
            let root = if base.ends_with("/v1beta") {
                base.to_string()
            } else {
                format!("{base}/v1beta")
            };
            if stream {
                format!("{root}/models/{model}:streamGenerateContent?alt=sse")
            } else {
                format!("{root}/models/{model}:generateContent")
            }
        }
    }
}

/// Upstream endpoint URL for `model` on `provider`: `base` plus the provider's `path`
/// override when it has one (e.g. Perplexity-style `/chat/completions` without `/v1`),
/// otherwise the wire format's default path (see [`url`]).
pub fn endpoint(provider: &Provider, base: &str, model: &str, stream: bool) -> String {
    match provider.path.as_deref().filter(|p| !p.is_empty()) {
        Some(path) if provider.wire != WireFormat::Gemini => {
            format!("{}{path}", base.trim_end_matches('/'))
        }
        _ => url(provider.wire, base, model, stream),
    }
}

/// Build an upstream request (headers + JSON body).
pub fn build(
    client: &reqwest::Client,
    target: &Target<'_>,
    url: &str,
    body: &Value,
    stream: bool,
    client_format: WireFormat,
    client_headers: &HeaderMap,
) -> reqwest::RequestBuilder {
    let mut rb = client
        .post(url)
        .header("content-type", "application/json")
        .header(
            "accept",
            if stream {
                "text/event-stream"
            } else {
                "application/json"
            },
        );
    for (k, v) in &target.provider.headers {
        rb = rb.header(k.as_str(), v.as_str());
    }
    if let Some(secret) = target.secret.filter(|s| !s.is_empty()) {
        rb = match &target.provider.auth {
            AuthKind::Bearer | AuthKind::None => rb.bearer_auth(secret),
            AuthKind::Header { header } => rb.header(header.as_str(), secret),
        };
    }
    if target.provider.wire == WireFormat::AnthropicMessages
        && client_format == WireFormat::AnthropicMessages
    {
        if let Some(beta) = client_headers
            .get("anthropic-beta")
            .and_then(|v| v.to_str().ok())
        {
            rb = rb.header("anthropic-beta", beta);
        }
    }
    rb.json(body)
}

/// `Retry-After` (seconds or HTTP date) / `retry-after-ms`.
pub fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    if let Some(ms) = headers
        .get("retry-after-ms")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
    {
        return Some(Duration::from_millis(ms as u64));
    }
    let v = headers.get("retry-after")?.to_str().ok()?.trim();
    if let Ok(secs) = v.parse::<f64>() {
        if secs.is_finite() && secs >= 0.0 {
            return Some(Duration::from_millis((secs * 1000.0) as u64));
        }
        return None;
    }
    let when = jiff::fmt::rfc2822::parse(v).ok()?.timestamp();
    let ms = when.as_millisecond() - jiff::Timestamp::now().as_millisecond();
    u64::try_from(ms).ok().map(Duration::from_millis)
}

/// Read at most `cap` bytes of a response body.
pub async fn read_capped(mut resp: reqwest::Response, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        let room = cap.saturating_sub(out.len());
        out.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if out.len() >= cap {
            break;
        }
    }
    out
}

/// Human-readable message from an upstream error body (any dialect).
pub fn error_message(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    if let Ok(v) = serde_json::from_str::<Value>(&text) {
        let candidates = [
            v.pointer("/error/message"),
            v.pointer("/message"),
            v.pointer("/error"),
            v.pointer("/0/error/message"),
            v.pointer("/detail"),
        ];
        for c in candidates.into_iter().flatten() {
            if let Some(s) = c.as_str() {
                if !s.trim().is_empty() {
                    return crate::util::truncate(s.trim(), 1000);
                }
            }
        }
    }
    let t = text.trim();
    if t.is_empty() {
        "(empty body)".into()
    } else {
        crate::util::truncate(t, 1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            url(
                WireFormat::OpenaiChat,
                "https://openrouter.ai/api",
                "x",
                false
            ),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(
            url(WireFormat::OpenaiChat, "http://h:11434/v1/", "x", true),
            "http://h:11434/v1/chat/completions"
        );
        assert_eq!(
            url(
                WireFormat::AnthropicMessages,
                "https://api.anthropic.com",
                "x",
                true
            ),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            url(WireFormat::Gemini, "https://g.test", "gemini-x", true),
            "https://g.test/v1beta/models/gemini-x:streamGenerateContent?alt=sse"
        );
        assert_eq!(
            url(WireFormat::Gemini, "https://g.test", "gemini-x", false),
            "https://g.test/v1beta/models/gemini-x:generateContent"
        );
    }

    #[test]
    fn endpoint_uses_path_override() {
        let src = r#"
id = "acme"
name = "Acme"
wire = "openai-chat"
base_url = "https://api.acme.test/v1/openai"
path = "/chat/completions"
auth = { kind = "bearer" }
[[models]]
id = "m"
context = 1000
"#;
        let p = hub_registry::Registry::parse_provider("acme.toml", src).expect("parse");
        assert_eq!(
            endpoint(&p, &p.base_url, "m", true),
            "https://api.acme.test/v1/openai/chat/completions"
        );
        // A per-account base URL override keeps the path.
        assert_eq!(
            endpoint(&p, "https://proxy.test/", "m", false),
            "https://proxy.test/chat/completions"
        );
        let mut plain = p.clone();
        plain.path = None;
        assert_eq!(
            endpoint(&plain, "https://api.acme.test", "m", false),
            "https://api.acme.test/v1/chat/completions"
        );
    }

    #[test]
    fn retry_after_parsing() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert("retry-after", "7".parse().unwrap());
        assert_eq!(retry_after(&h), Some(Duration::from_secs(7)));
        h.insert("retry-after-ms", "1500".parse().unwrap());
        assert_eq!(retry_after(&h), Some(Duration::from_millis(1500)));
        let empty = reqwest::header::HeaderMap::new();
        assert_eq!(retry_after(&empty), None);
    }

    #[test]
    fn error_messages() {
        assert_eq!(
            error_message(br#"{"type":"error","error":{"type":"x","message":"bad thing"}}"#),
            "bad thing"
        );
        assert_eq!(error_message(br#"{"error":"plain"}"#), "plain");
        assert_eq!(error_message(b"oops"), "oops");
        assert_eq!(error_message(b""), "(empty body)");
    }
}
