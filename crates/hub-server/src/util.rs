//! Small helpers.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Local day `YYYY-MM-DD` (matches hub-store's `day` column).
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn new_account_id() -> String {
    let u = uuid::Uuid::new_v4().simple().to_string();
    format!("acc_{}", &u[..12])
}

pub fn new_request_id() -> String {
    format!("req_{}", uuid::Uuid::now_v7().simple())
}

/// Constant-time string comparison (length is not secret).
pub fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Detect the calling tool from its User-Agent.
pub fn detect_client(user_agent: &str) -> Option<String> {
    let ua = user_agent.to_ascii_lowercase();
    let id = if ua.contains("claude-cli") || ua.contains("claude-code") {
        "claude-code"
    } else if ua.contains("codex") {
        "codex"
    } else if ua.contains("opencode") {
        "opencode"
    } else if ua.contains("cline") {
        "cline"
    } else if ua.contains("cursor") {
        "cursor"
    } else {
        return None;
    };
    Some(id.to_string())
}

/// `{"error": msg}` with `status`.
pub fn api_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

/// Truncate to `max` chars with an ellipsis.
pub fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Max chars of upstream error text kept in logs, route reasons and health.
pub const LOGGED_ERROR_CHARS: usize = 300;

fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '/')
}

/// Whether a token looks like a credential (`sk-...`, `AIza...`, long base64/hex).
fn looks_like_key(tok: &str) -> bool {
    let t = tok.trim_matches(|c| c == '/' || c == '-');
    let n = t.len();
    if (t.starts_with("sk-") || t.starts_with("sk_")) && n >= 12 {
        return true;
    }
    if t.starts_with("AIza") && n >= 20 {
        return true;
    }
    if n >= 32 {
        let digits = t.chars().filter(char::is_ascii_digit).count();
        let alpha = t.chars().filter(char::is_ascii_alphabetic).count();
        // Long mixed letter+digit runs: API keys, bearer tokens, base64 blobs.
        return digits >= 4 && alpha >= 4 && !t.contains("//");
    }
    false
}

/// Replace anything that looks like an API key or token with `[redacted]`.
pub fn redact(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut tok = String::new();
    let flush = |tok: &mut String, out: &mut String| {
        if !tok.is_empty() {
            if looks_like_key(tok) {
                out.push_str("[redacted]");
            } else {
                out.push_str(tok);
            }
            tok.clear();
        }
    };
    for c in s.chars() {
        if key_char(c) {
            tok.push(c);
        } else {
            flush(&mut tok, &mut out);
            out.push(c);
        }
    }
    flush(&mut tok, &mut out);
    out
}

/// Upstream error text as stored in logs: redacted and at most
/// [`LOGGED_ERROR_CHARS`] chars (it may echo parts of the prompt).
pub fn scrub(s: &str) -> String {
    truncate(&redact(s.trim()), LOGGED_ERROR_CHARS)
}

/// Mask a key for display: `sk-hub-abcd…wxyz`.
pub fn mask_key(key: &str) -> String {
    let n = key.chars().count();
    if n <= 12 {
        return "•".repeat(n);
    }
    let head: String = key.chars().take(10).collect();
    let tail: String = key.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_detection() {
        assert_eq!(
            detect_client("claude-cli/2.1.0 (external, cli)").as_deref(),
            Some("claude-code")
        );
        assert_eq!(detect_client("codex_cli_rs/0.40").as_deref(), Some("codex"));
        assert_eq!(detect_client("opencode/1.0").as_deref(), Some("opencode"));
        assert_eq!(detect_client("curl/8"), None);
    }

    #[test]
    fn constant_time_eq() {
        assert!(ct_eq("abc", "abc"));
        assert!(!ct_eq("abc", "abd"));
        assert!(!ct_eq("abc", "abcd"));
    }

    #[test]
    fn redaction() {
        assert_eq!(
            redact("invalid key sk-ant-api03-abcdefGHIJ1234 for user"),
            "invalid key [redacted] for user"
        );
        assert_eq!(
            redact("key=AIzaSyA1234567890abcdefghijk."),
            "key=[redacted]."
        );
        assert_eq!(
            redact("Bearer ZXlKaGJHY2lPaUpJVXpJMU5pSjkuZXlKemRXSWlPaUl4TWpNME5UWWlmUQ"),
            "Bearer [redacted]"
        );
        // Ordinary error text survives.
        let plain = "messages.3.content: Input should be a valid list (model gpt-6-luna, 429)";
        assert_eq!(redact(plain), plain);
        assert_eq!(
            redact("https://api.openai.com/v1/chat/completions"),
            "https://api.openai.com/v1/chat/completions"
        );
    }

    #[test]
    fn scrub_caps_length() {
        let long = "é".repeat(1000);
        assert_eq!(scrub(&long).chars().count(), LOGGED_ERROR_CHARS + 1);
        assert_eq!(scrub(" x sk-hub-0123456789abcdef "), "x [redacted]");
    }

    #[test]
    fn masking() {
        assert_eq!(mask_key("sk-hub-abcdefghijklmnop"), "sk-hub-abc…mnop");
        assert_eq!(mask_key("short"), "•••••");
    }
}
