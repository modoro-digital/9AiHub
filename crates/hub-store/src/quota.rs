//! Manual quota limits (ADR-011): `[quota]` in config.toml, reset-window math and the
//! per-account usage query that counts them from the request log.

use std::collections::BTreeMap;

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, Zoned};
use serde::{Deserialize, Serialize};

use crate::store::to_u64;
use crate::{Result, Store};

/// `[quota]`: quota tracking settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct QuotaConfig {
    /// Call documented, free key-info endpoints (OpenRouter `GET /api/v1/key`,
    /// DeepSeek `GET /user/balance`) when the Quota page asks. Off by default.
    pub probe_key_info: bool,
    /// Limits for one provider account, by account id (wins over `providers`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub accounts: BTreeMap<String, ManualLimits>,
    /// Limits applied to every account of a provider, by provider id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub providers: BTreeMap<String, ManualLimits>,
}

impl QuotaConfig {
    /// Limits that apply to an account, and whether they come from its provider.
    pub fn limits_for(&self, account_id: &str, provider: &str) -> Option<(&ManualLimits, bool)> {
        if let Some(l) = self.accounts.get(account_id).filter(|l| l.any()) {
            return Some((l, false));
        }
        self.providers
            .get(provider)
            .filter(|l| l.any())
            .map(|l| (l, true))
    }

    /// Validate every entry (timezones, ranges).
    pub fn validate(&self) -> std::result::Result<(), String> {
        for (k, l) in self.accounts.iter().chain(self.providers.iter()) {
            l.validate().map_err(|e| format!("{k}: {e}"))?;
        }
        Ok(())
    }
}

/// User-entered limits for providers that expose nothing (counted by the hub).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ManualLimits {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_requests: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monthly_requests: Option<u64>,
    /// Input + output tokens per day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monthly_tokens: Option<u64>,
    /// Monthly budget in USD (hub-computed cost).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monthly_usd: Option<f64>,
    /// Local hour (0–23) at which daily windows reset. Default 0 (midnight).
    pub reset_hour: u8,
    /// Day of month (1–28) at which monthly windows reset. Default 1.
    pub reset_day: u8,
    /// IANA timezone (e.g. `America/Los_Angeles`, `UTC`); `None` = this machine's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

impl Default for ManualLimits {
    fn default() -> Self {
        Self {
            daily_requests: None,
            monthly_requests: None,
            daily_tokens: None,
            monthly_tokens: None,
            monthly_usd: None,
            reset_hour: 0,
            reset_day: 1,
            timezone: None,
        }
    }
}

impl ManualLimits {
    /// Whether any limit is set.
    pub fn any(&self) -> bool {
        self.daily_requests.is_some()
            || self.monthly_requests.is_some()
            || self.daily_tokens.is_some()
            || self.monthly_tokens.is_some()
            || self.monthly_usd.is_some()
    }

    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.reset_hour > 23 {
            return Err("reset_hour must be 0-23".into());
        }
        if !(1..=28).contains(&self.reset_day) {
            return Err("reset_day must be 1-28".into());
        }
        if let Some(u) = self.monthly_usd {
            if !u.is_finite() || u < 0.0 {
                return Err("monthly_usd must be >= 0".into());
            }
        }
        self.tz()?;
        Ok(())
    }

    /// The configured timezone (system timezone when unset).
    pub fn tz(&self) -> std::result::Result<TimeZone, String> {
        match self.timezone.as_deref().map(str::trim) {
            None | Some("") => Ok(TimeZone::system()),
            Some(name) => TimeZone::get(name).map_err(|_| format!("unknown timezone '{name}'")),
        }
    }

    /// Current daily and monthly windows at `now`.
    pub fn windows(&self, now: Timestamp) -> std::result::Result<QuotaWindows, String> {
        let tz = self.tz()?;
        Ok(windows_at(
            &now.to_zoned(tz),
            self.reset_hour.min(23),
            self.reset_day.clamp(1, 28),
        ))
    }
}

/// Unix-ms bounds of the current daily and monthly windows (`[start, end)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct QuotaWindows {
    pub day_start_ms: i64,
    pub day_end_ms: i64,
    pub month_start_ms: i64,
    pub month_end_ms: i64,
}

fn at(date: Date, hour: u8, tz: &TimeZone) -> i64 {
    let dt = DateTime::from_parts(date, Time::constant(hour as i8, 0, 0, 0));
    // DST gaps/folds resolve "compatibly" (the later instant for gaps).
    dt.to_zoned(tz.clone())
        .map(|z| z.timestamp().as_millisecond())
        .unwrap_or(i64::MAX)
}

/// Window math: the daily window starts at the most recent `reset_hour:00` local time at
/// or before `now`; the monthly window at the most recent `reset_day` of a month at
/// `reset_hour:00`.
pub fn windows_at(now: &Zoned, reset_hour: u8, reset_day: u8) -> QuotaWindows {
    let tz = now.time_zone().clone();
    let now_ms = now.timestamp().as_millisecond();
    let today = now.date();
    let mut day_start = today;
    if at(today, reset_hour, &tz) > now_ms {
        day_start = today.yesterday().unwrap_or(today);
    }
    let day_end = day_start.tomorrow().unwrap_or(day_start);

    let this_month = Date::new(today.year(), today.month(), reset_day as i8).unwrap_or(today);
    let month_start = if at(this_month, reset_hour, &tz) > now_ms {
        this_month.checked_sub(1.month()).unwrap_or(this_month)
    } else {
        this_month
    };
    let month_end = month_start.checked_add(1.month()).unwrap_or(month_start);
    QuotaWindows {
        day_start_ms: at(day_start, reset_hour, &tz),
        day_end_ms: at(day_end, reset_hour, &tz),
        month_start_ms: at(month_start, reset_hour, &tz),
        month_end_ms: at(month_end, reset_hour, &tz),
    }
}

/// Requests, tokens and cost an account used in a window.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct AccountUsage {
    pub requests: u64,
    pub tokens: u64,
    pub cost_usd: f64,
}

impl Store {
    /// Usage of `account_id` in `[since_ms, until_ms)`, counted from the request log
    /// (every logged request that reached this account, successful or not).
    pub fn account_usage_between(
        &self,
        account_id: &str,
        since_ms: i64,
        until_ms: i64,
    ) -> Result<AccountUsage> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT COUNT(*), COALESCE(SUM(input_tokens + output_tokens), 0),
                    COALESCE(SUM(cost_usd), 0)
             FROM requests WHERE ts_ms >= ?1 AND ts_ms < ?2 AND account_id = ?3",
        )?;
        Ok(
            stmt.query_row(rusqlite::params![since_ms, until_ms, account_id], |r| {
                Ok(AccountUsage {
                    requests: to_u64(r.get(0)?),
                    tokens: to_u64(r.get(1)?),
                    cost_usd: r.get(2)?,
                })
            })?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn ms(s: &str) -> i64 {
        z(s).timestamp().as_millisecond()
    }

    #[test]
    fn midnight_windows_in_utc() {
        let w = windows_at(&z("2026-12-22T10:30:00+00:00[UTC]"), 0, 1);
        assert_eq!(w.day_start_ms, ms("2026-12-22T00:00:00+00:00[UTC]"));
        assert_eq!(w.day_end_ms, ms("2026-12-23T00:00:00+00:00[UTC]"));
        assert_eq!(w.month_start_ms, ms("2026-12-01T00:00:00+00:00[UTC]"));
        assert_eq!(w.month_end_ms, ms("2027-01-01T00:00:00+00:00[UTC]"));
    }

    #[test]
    fn reset_hour_before_and_after() {
        // 05:00 in Los Angeles, reset at 07:00 → window started yesterday 07:00.
        let w = windows_at(&z("2026-12-22T05:00:00-08:00[America/Los_Angeles]"), 7, 1);
        assert_eq!(
            w.day_start_ms,
            ms("2026-12-21T07:00:00-08:00[America/Los_Angeles]")
        );
        assert_eq!(
            w.day_end_ms,
            ms("2026-12-22T07:00:00-08:00[America/Los_Angeles]")
        );
        // 07:00 exactly → new window.
        let w = windows_at(&z("2026-12-22T07:00:00-08:00[America/Los_Angeles]"), 7, 1);
        assert_eq!(
            w.day_start_ms,
            ms("2026-12-22T07:00:00-08:00[America/Los_Angeles]")
        );
    }

    #[test]
    fn monthly_reset_day_rolls_back_a_month() {
        let w = windows_at(&z("2026-03-10T12:00:00+07:00[Asia/Ho_Chi_Minh]"), 0, 15);
        assert_eq!(
            w.month_start_ms,
            ms("2026-02-15T00:00:00+07:00[Asia/Ho_Chi_Minh]")
        );
        assert_eq!(
            w.month_end_ms,
            ms("2026-03-15T00:00:00+07:00[Asia/Ho_Chi_Minh]")
        );
        // January → December of the previous year.
        let w = windows_at(&z("2026-01-02T00:00:00+00:00[UTC]"), 0, 5);
        assert_eq!(w.month_start_ms, ms("2025-12-05T00:00:00+00:00[UTC]"));
    }

    #[test]
    fn dst_day_is_23_hours() {
        // US spring-forward 2026-03-08: the local day is 23 hours long.
        let w = windows_at(&z("2026-03-08T12:00:00-07:00[America/Los_Angeles]"), 0, 1);
        assert_eq!(w.day_end_ms - w.day_start_ms, 23 * 3_600_000);
    }

    #[test]
    fn same_instant_differs_by_timezone() {
        let now: Timestamp = "2026-12-22T02:00:00Z".parse().unwrap();
        let mut l = ManualLimits {
            daily_requests: Some(10),
            reset_day: 1,
            timezone: Some("UTC".into()),
            ..Default::default()
        };
        let utc = l.windows(now).unwrap();
        l.timezone = Some("America/New_York".into());
        let ny = l.windows(now).unwrap();
        // 02:00 UTC is still Dec 21 in New York.
        assert_eq!(utc.day_start_ms, ms("2026-12-22T00:00:00+00:00[UTC]"));
        assert_eq!(
            ny.day_start_ms,
            ms("2026-12-21T00:00:00-05:00[America/New_York]")
        );
    }

    #[test]
    fn validation() {
        let mut l = ManualLimits {
            reset_day: 1,
            ..Default::default()
        };
        assert!(l.validate().is_ok());
        assert!(!l.any());
        l.timezone = Some("Mars/Olympus".into());
        assert!(l.validate().unwrap_err().contains("timezone"));
        l.timezone = None;
        l.reset_hour = 24;
        assert!(l.validate().is_err());
        l.reset_hour = 0;
        l.reset_day = 29;
        assert!(l.validate().is_err());
        l.reset_day = 1;
        l.monthly_usd = Some(-1.0);
        assert!(l.validate().is_err());
    }

    #[test]
    fn account_overrides_provider() {
        let mut q = QuotaConfig::default();
        let lim = |n| ManualLimits {
            daily_requests: Some(n),
            reset_day: 1,
            ..Default::default()
        };
        q.providers.insert("groq".into(), lim(100));
        assert_eq!(
            q.limits_for("a", "groq").unwrap().0.daily_requests,
            Some(100)
        );
        assert!(q.limits_for("a", "groq").unwrap().1);
        q.accounts.insert("a".into(), lim(5));
        assert_eq!(q.limits_for("a", "groq").unwrap().0.daily_requests, Some(5));
        assert!(q.limits_for("a", "openai").is_some());
        assert!(q.limits_for("b", "openai").is_none());
        let parsed: QuotaConfig = toml::from_str("[providers.groq]\ndaily_requests = 3\n").unwrap();
        assert_eq!(parsed.providers["groq"].reset_day, 1);
    }

    #[test]
    fn usage_between_counts_rows() {
        let s = Store::open_in_memory().unwrap();
        let log = |id: &str, ts: i64, acct: Option<&str>| crate::RequestLog {
            id: id.into(),
            ts_ms: ts,
            client_format: "openai".into(),
            requested_model: "m".into(),
            account_id: acct.map(str::to_string),
            input_tokens: 10,
            output_tokens: 5,
            cost_usd: 0.5,
            status: 200,
            ..Default::default()
        };
        s.insert_requests(&[
            log("1", 1_000, Some("a")),
            log("2", 2_000, Some("a")),
            log("3", 3_000, Some("b")),
            log("4", 9_000, Some("a")),
            log("5", 2_500, None),
        ])
        .unwrap();
        let u = s.account_usage_between("a", 1_000, 9_000).unwrap();
        assert_eq!(u.requests, 2);
        assert_eq!(u.tokens, 30);
        assert!((u.cost_usd - 1.0).abs() < 1e-9);
    }
}
