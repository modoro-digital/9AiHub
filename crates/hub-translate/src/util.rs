//! Small helpers shared by the format modules.

use hub_ir::{ChatRequest, ContentPart, ImageSource, WireFormat};
use serde_json::{Map, Value};

use crate::SOURCE_FORMAT_KEY;

/// 24 hex chars of a random v4 UUID.
pub(crate) fn short_id() -> String {
    let s = uuid::Uuid::new_v4().simple().to_string();
    s.chars().take(24).collect()
}

/// Synthesized tool-call id (`call_` + short uuid).
pub(crate) fn tool_call_id() -> String {
    format!("call_{}", short_id())
}

/// Seconds since the Unix epoch (0 if the clock is before 1970).
pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn get_u32(v: Option<&Value>) -> Option<u32> {
    let v = v?;
    if let Some(n) = v.as_u64() {
        return Some(u32::try_from(n).unwrap_or(u32::MAX));
    }
    // Some clients send floats like 4096.0.
    v.as_f64()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .map(|f| f.min(u32::MAX as f64) as u32)
}

pub(crate) fn get_u64(v: Option<&Value>) -> u64 {
    v.and_then(Value::as_u64).unwrap_or(0)
}

pub(crate) fn get_f32(v: Option<&Value>) -> Option<f32> {
    v.and_then(Value::as_f64).map(|f| f as f32)
}

pub(crate) fn get_str(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

/// `"stop"` may be a string or an array of strings.
pub(crate) fn stop_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// Parse a tool-call `arguments` string. Empty → `{}`; invalid JSON is kept
/// as `{"_raw": "..."}` so nothing is lost.
pub(crate) fn parse_args(s: &str) -> Value {
    if s.trim().is_empty() {
        return Value::Object(Map::new());
    }
    match serde_json::from_str::<Value>(s) {
        Ok(v) => v,
        Err(_) => {
            let mut m = Map::new();
            m.insert("_raw".into(), Value::String(s.to_string()));
            Value::Object(m)
        }
    }
}

/// Tool input must be a JSON object for Anthropic/Gemini.
pub(crate) fn ensure_object(v: &Value) -> Value {
    match v {
        Value::Object(_) => v.clone(),
        Value::Null => Value::Object(Map::new()),
        other => {
            let mut m = Map::new();
            m.insert("input".into(), other.clone());
            Value::Object(m)
        }
    }
}

/// `data:<mime>;base64,<data>` → (mime, data).
pub(crate) fn parse_data_uri(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    let mime = if mime.is_empty() { "image/png" } else { mime };
    Some((mime.to_string(), data.to_string()))
}

pub(crate) fn image_from_url(url: &str) -> ContentPart {
    let source = match parse_data_uri(url) {
        Some((media_type, data)) => ImageSource::Base64 { media_type, data },
        None => ImageSource::Url {
            url: url.to_string(),
        },
    };
    ContentPart::Image { source }
}

pub(crate) fn image_to_url(src: &ImageSource) -> String {
    match src {
        ImageSource::Base64 { media_type, data } => format!("data:{media_type};base64,{data}"),
        ImageSource::Url { url } => url.clone(),
    }
}

/// Guess an image MIME type from a URL's extension.
pub(crate) fn guess_mime(url: &str) -> &'static str {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    if path.ends_with(".png") {
        "image/png"
    } else if path.ends_with(".gif") {
        "image/gif"
    } else if path.ends_with(".webp") {
        "image/webp"
    } else if path.ends_with(".pdf") {
        "application/pdf"
    } else {
        "image/jpeg"
    }
}

/// Text of all text parts joined by `sep`.
pub(crate) fn join_text(parts: &[ContentPart], sep: &str) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            ContentPart::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(sep)
}

/// Copy `req.extra` into `body` when the request was decoded from the same
/// wire format we are encoding to. Fields we already set win.
pub(crate) fn merge_extra(body: &mut Map<String, Value>, req: &ChatRequest, format: WireFormat) {
    if source_format(req) != Some(format) {
        return;
    }
    for (k, v) in &req.extra {
        if k == SOURCE_FORMAT_KEY || body.contains_key(k) {
            continue;
        }
        body.insert(k.clone(), v.clone());
    }
}

pub(crate) fn source_format(req: &ChatRequest) -> Option<WireFormat> {
    match req.extra.get(SOURCE_FORMAT_KEY).and_then(Value::as_str) {
        Some("openai-chat") => Some(WireFormat::OpenaiChat),
        Some("anthropic-messages") => Some(WireFormat::AnthropicMessages),
        Some("gemini") => Some(WireFormat::Gemini),
        _ => None,
    }
}

/// Map an OpenAI-style `reasoning_effort` to a thinking budget.
pub(crate) fn effort_to_budget(effort: &str) -> Option<u32> {
    match effort {
        "minimal" => Some(1024),
        "low" => Some(2048),
        "medium" => Some(8192),
        "high" => Some(24576),
        _ => None,
    }
}

pub(crate) fn budget_to_effort(budget: u32) -> &'static str {
    if budget <= 4096 {
        "low"
    } else if budget <= 16384 {
        "medium"
    } else {
        "high"
    }
}

/// f32 → JSON number without float widening noise (0.9f32 → 0.9, not 0.8999999761581421).
pub(crate) fn f32_json(f: f32) -> Value {
    format!("{f}")
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_uri() {
        assert_eq!(
            parse_data_uri("data:image/jpeg;base64,AAA="),
            Some(("image/jpeg".into(), "AAA=".into()))
        );
        assert_eq!(parse_data_uri("https://x/y.png"), None);
        assert_eq!(parse_data_uri("data:text/plain,hello"), None);
    }

    #[test]
    fn args() {
        assert_eq!(parse_args(""), serde_json::json!({}));
        assert_eq!(parse_args("{\"a\":1}"), serde_json::json!({"a": 1}));
        assert_eq!(parse_args("{bad"), serde_json::json!({"_raw": "{bad"}));
    }

    #[test]
    fn floats_and_ints() {
        assert_eq!(f32_json(0.9).to_string(), "0.9");
        assert_eq!(get_u32(Some(&serde_json::json!(4096.0))), Some(4096));
        assert_eq!(get_u32(Some(&serde_json::json!(-1))), None);
        assert_eq!(guess_mime("https://a/b.PNG?x=1"), "image/png");
        assert!(tool_call_id().starts_with("call_"));
        assert_eq!(tool_call_id().len(), 29);
    }
}
