//! Passive quota signals (ADR-011): parse the rate-limit headers providers already
//! return on normal responses. Pure functions; no I/O, no extra upstream calls.
//!
//! Header families (verified against the official docs on 2026-12-22):
//! - OpenAI: `x-ratelimit-{limit,remaining}-{requests,tokens}`, `x-ratelimit-reset-{requests,tokens}`
//!   with Go-style durations such as `1s` / `6m0s`, plus `-project-tokens` variants.
//!   <https://developers.openai.com/api/docs/guides/rate-limits>
//! - Groq: same names; `requests` is per day (RPD) and `tokens` per minute (TPM); resets like
//!   `2m59.56s` / `7.66s`. <https://console.groq.com/docs/rate-limits>
//! - Anthropic: `anthropic-ratelimit-{requests,tokens,input-tokens,output-tokens}-{limit,remaining,reset}`,
//!   reset as an RFC 3339 timestamp; token counts rounded to the nearest thousand.
//!   <https://platform.claude.com/docs/en/api/rate-limits>
//! - OpenRouter: `X-RateLimit-Limit` / `-Remaining` / `-Reset` only on its own 429s (successful
//!   responses carry none). <https://openrouter.ai/docs/api/reference/limits>
//! - DigitalOcean serverless inference: `x-ratelimit-*-tokens-per-day` / `-per-minute`, reset as a
//!   Unix timestamp in seconds or `0`.
//!   <https://docs.digitalocean.com/products/inference/reference/quota-specific-response-headers/>
//! - Cerebras documents no rate-limit headers; if its `x-ratelimit-*-requests-day` style headers
//!   appear they are parsed by the same generic `x-ratelimit-` rule.
//!
//! Any other provider using the `x-ratelimit-{limit,remaining,reset}-<window>` convention is picked
//! up generically.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

/// One rate-limit window reported by a provider (e.g. `requests`, `tokens`,
/// `tokens-per-day`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RateWindow {
    pub name: String,
    pub limit: Option<u64>,
    pub remaining: Option<u64>,
    /// Time until the window resets, relative to when the headers were parsed.
    pub reset_after: Option<Duration>,
}

impl RateWindow {
    /// Fraction used (`0.0..=1.0`) when both limit and remaining are known.
    pub fn used_fraction(&self) -> Option<f64> {
        match (self.limit, self.remaining) {
            (Some(l), Some(r)) if l > 0 => Some((1.0 - r as f64 / l as f64).clamp(0.0, 1.0)),
            _ => None,
        }
    }

    /// No requests/tokens left in this window and a reset is pending.
    pub fn exhausted(&self) -> bool {
        self.remaining == Some(0) && self.reset_after.is_some_and(|d| !d.is_zero())
    }
}

#[derive(Clone, Copy)]
enum Field {
    Limit,
    Remaining,
    Reset,
}

fn field(s: &str) -> Option<Field> {
    match s {
        "limit" => Some(Field::Limit),
        "remaining" => Some(Field::Remaining),
        "reset" => Some(Field::Reset),
        _ => None,
    }
}

/// Split a lowercased header name into `(window, field)`.
fn classify_header(name: &str) -> Option<(String, Field)> {
    if let Some(rest) = name.strip_prefix("anthropic-ratelimit-") {
        // `requests-limit`, `input-tokens-reset`, …
        let (window, f) = rest.rsplit_once('-')?;
        return Some((window.to_string(), field(f)?));
    }
    if let Some(rest) = name.strip_prefix("x-ratelimit-") {
        // `limit-requests`, `reset-tokens-per-day`, `remaining` (OpenRouter), …
        let (f, window) = rest.split_once('-').unwrap_or((rest, ""));
        let window = if window.is_empty() {
            "requests"
        } else {
            window
        };
        return Some((window.to_string(), field(f)?));
    }
    None
}

fn parse_count(v: &str) -> Option<u64> {
    let v = v.trim();
    if let Ok(n) = v.parse::<u64>() {
        return Some(n);
    }
    let f = v.parse::<f64>().ok()?;
    (f.is_finite() && f >= 0.0).then(|| f.round() as u64)
}

/// Go-style duration (`6m0s`, `2m59.56s`, `1h2m`, `250ms`, `7.66s`).
fn parse_go_duration(v: &str) -> Option<Duration> {
    let mut total = 0f64;
    let mut num = String::new();
    let mut chars = v.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let mut unit = c.to_string();
        while let Some(&n) = chars.peek() {
            if n.is_ascii_alphabetic() {
                unit.push(n);
                chars.next();
            } else {
                break;
            }
        }
        let n: f64 = num.parse().ok()?;
        num.clear();
        let secs = match unit.as_str() {
            "h" => n * 3600.0,
            "m" => n * 60.0,
            "s" => n,
            "ms" => n / 1000.0,
            "us" | "µs" => n / 1_000_000.0,
            "ns" => n / 1_000_000_000.0,
            _ => return None,
        };
        total += secs;
        any = true;
    }
    if !num.is_empty() || !any || !total.is_finite() {
        return None;
    }
    Some(Duration::from_millis(
        (total.max(0.0) * 1000.0).round() as u64
    ))
}

/// Normalise a reset value to "resets in". Accepts a Go-style duration, plain seconds,
/// a Unix timestamp in seconds or milliseconds, or an RFC 3339 timestamp. `0` = no
/// pending reset (DigitalOcean).
pub fn parse_reset(v: &str, now_unix_ms: i64) -> Option<Duration> {
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    if let Ok(n) = v.parse::<f64>() {
        if !n.is_finite() || n <= 0.0 {
            return None;
        }
        let ms = if n > 1e12 {
            n - now_unix_ms as f64
        } else if n > 1e9 {
            n * 1000.0 - now_unix_ms as f64
        } else {
            n * 1000.0
        };
        return Some(Duration::from_millis(ms.max(0.0).round() as u64));
    }
    if v.contains('T') && v.contains('-') {
        let ts: jiff::Timestamp = v.parse().ok()?;
        let ms = ts.as_millisecond() - now_unix_ms;
        return Some(Duration::from_millis(ms.max(0) as u64));
    }
    parse_go_duration(v)
}

/// Parse every recognised rate-limit header. Unknown headers are ignored; windows are
/// returned sorted by name. `now_unix_ms` converts absolute reset timestamps.
pub fn parse_rate_limit_headers<'a, I>(headers: I, now_unix_ms: i64) -> Vec<RateWindow>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let mut map: BTreeMap<String, RateWindow> = BTreeMap::new();
    for (name, value) in headers {
        let lower = name.to_ascii_lowercase();
        let Some((window, f)) = classify_header(&lower) else {
            continue;
        };
        let w = map.entry(window.clone()).or_insert_with(|| RateWindow {
            name: window,
            ..Default::default()
        });
        match f {
            Field::Limit => w.limit = parse_count(value).or(w.limit),
            Field::Remaining => w.remaining = parse_count(value).or(w.remaining),
            Field::Reset => w.reset_after = parse_reset(value, now_unix_ms).or(w.reset_after),
        }
    }
    map.into_values()
        .filter(|w| w.limit.is_some() || w.remaining.is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_766_400_000_000; // 2025-12-22T10:40:00Z

    fn parse(h: &[(&str, &str)]) -> Vec<RateWindow> {
        parse_rate_limit_headers(h.iter().copied(), NOW)
    }

    #[test]
    fn openai_headers() {
        let w = parse(&[
            ("x-ratelimit-limit-requests", "60"),
            ("x-ratelimit-limit-tokens", "150000"),
            ("x-ratelimit-remaining-requests", "59"),
            ("x-ratelimit-remaining-tokens", "149984"),
            ("x-ratelimit-reset-requests", "1s"),
            ("x-ratelimit-reset-tokens", "6m0s"),
            ("content-type", "application/json"),
        ]);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].name, "requests");
        assert_eq!(w[0].limit, Some(60));
        assert_eq!(w[0].remaining, Some(59));
        assert_eq!(w[0].reset_after, Some(Duration::from_secs(1)));
        assert_eq!(w[1].name, "tokens");
        assert_eq!(w[1].reset_after, Some(Duration::from_secs(360)));
        assert!(!w[0].exhausted());
        assert!((w[0].used_fraction().unwrap() - 1.0 / 60.0).abs() < 1e-9);
    }

    #[test]
    fn openai_project_tokens() {
        let w = parse(&[
            ("x-ratelimit-limit-project-tokens", "60000"),
            ("x-ratelimit-remaining-project-tokens", "57000"),
            ("x-ratelimit-reset-project-tokens", "3s"),
        ]);
        assert_eq!(w[0].name, "project-tokens");
        assert_eq!(w[0].remaining, Some(57000));
    }

    #[test]
    fn groq_fractional_durations() {
        let w = parse(&[
            ("X-RateLimit-Limit-Requests", "14400"),
            ("X-RateLimit-Remaining-Requests", "0"),
            ("X-RateLimit-Reset-Requests", "2m59.56s"),
            ("x-ratelimit-limit-tokens", "18000"),
            ("x-ratelimit-remaining-tokens", "17997"),
            ("x-ratelimit-reset-tokens", "7.66s"),
        ]);
        assert_eq!(w[0].reset_after, Some(Duration::from_millis(179_560)));
        assert!(w[0].exhausted());
        assert_eq!(w[1].reset_after, Some(Duration::from_millis(7_660)));
    }

    #[test]
    fn anthropic_rfc3339() {
        let w = parse(&[
            ("anthropic-ratelimit-requests-limit", "50"),
            ("anthropic-ratelimit-requests-remaining", "49"),
            ("anthropic-ratelimit-requests-reset", "2025-12-22T10:41:00Z"),
            ("anthropic-ratelimit-input-tokens-limit", "40000"),
            ("anthropic-ratelimit-input-tokens-remaining", "0"),
            (
                "anthropic-ratelimit-input-tokens-reset",
                "2025-12-22T10:40:30+00:00",
            ),
            ("anthropic-ratelimit-output-tokens-limit", "8000"),
            ("anthropic-ratelimit-output-tokens-remaining", "8000"),
        ]);
        let names: Vec<&str> = w.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(names, ["input-tokens", "output-tokens", "requests"]);
        assert_eq!(w[2].reset_after, Some(Duration::from_secs(60)));
        assert_eq!(w[0].reset_after, Some(Duration::from_secs(30)));
        assert!(w[0].exhausted());
        // No reset header → never "exhausted" (we cannot know when to come back).
        assert!(!w[1].exhausted());
    }

    #[test]
    fn openrouter_429_epoch_ms() {
        let w = parse(&[
            ("X-RateLimit-Limit", "20"),
            ("X-RateLimit-Remaining", "0"),
            ("X-RateLimit-Reset", &(NOW + 42_000).to_string()),
        ]);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].name, "requests");
        assert_eq!(w[0].reset_after, Some(Duration::from_secs(42)));
        assert!(w[0].exhausted());
    }

    #[test]
    fn digitalocean_epoch_seconds_and_zero() {
        let w = parse(&[
            ("x-ratelimit-limit-tokens-per-day", "1000000"),
            ("x-ratelimit-remaining-tokens-per-day", "250000"),
            (
                "x-ratelimit-reset-tokens-per-day",
                &((NOW / 1000) + 3600).to_string(),
            ),
            ("x-ratelimit-limit-tokens-per-minute", "10000"),
            ("x-ratelimit-remaining-tokens-per-minute", "10000"),
            ("x-ratelimit-reset-tokens-per-minute", "0"),
        ]);
        assert_eq!(w[0].name, "tokens-per-day");
        assert_eq!(w[0].reset_after, Some(Duration::from_secs(3600)));
        assert_eq!(w[0].used_fraction(), Some(0.75));
        assert_eq!(w[1].reset_after, None);
    }

    #[test]
    fn cerebras_style_suffixes() {
        let w = parse(&[
            ("x-ratelimit-limit-requests-day", "14400"),
            ("x-ratelimit-remaining-requests-day", "14399"),
            ("x-ratelimit-reset-requests-day", "33011.38"),
        ]);
        assert_eq!(w[0].name, "requests-day");
        assert_eq!(w[0].reset_after, Some(Duration::from_millis(33_011_380)));
    }

    #[test]
    fn garbage_is_ignored() {
        let w = parse(&[
            ("x-ratelimit-limit-requests", "lots"),
            ("x-ratelimit-reset-requests", "soon"),
            ("x-ratelimit-bogus-requests", "1"),
            ("anthropic-ratelimit-requests", "5"),
        ]);
        assert!(w.is_empty());
        assert_eq!(parse_reset("", NOW), None);
        assert_eq!(parse_reset("-5", NOW), None);
        assert_eq!(parse_reset("1h2m3s", NOW), Some(Duration::from_secs(3723)));
        assert_eq!(parse_reset("250ms", NOW), Some(Duration::from_millis(250)));
        assert_eq!(parse_reset("5x", NOW), None);
        // A reset in the past means "already reset".
        assert_eq!(
            parse_reset("2020-01-01T00:00:00Z", NOW),
            Some(Duration::ZERO)
        );
    }
}
