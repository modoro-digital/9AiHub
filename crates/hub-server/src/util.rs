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
    fn masking() {
        assert_eq!(mask_key("sk-hub-abcdefghijklmnop"), "sk-hub-abc…mnop");
        assert_eq!(mask_key("short"), "•••••");
    }
}
