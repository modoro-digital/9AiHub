//! Usage analytics over the request ledger: totals with latency percentiles,
//! insights, per-dimension breakdowns, time series and client → provider routes.
//!
//! Every query here scans at most the rows in the requested window once or
//! twice (one grouped aggregate + one latency column scan), so a 100k-row
//! ledger answers in a few milliseconds (see the `perf_*` test in `tests.rs`).

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::ToSpan;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::store::{local_today, to_u64};
use crate::{ProviderStat, Result, Stats, Store};

/// Breakdown dimension for [`Store::breakdown_since`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dimension {
    Provider,
    Model,
    Client,
    Profile,
}

impl Dimension {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "provider" => Some(Self::Provider),
            "model" => Some(Self::Model),
            "client" => Some(Self::Client),
            "profile" => Some(Self::Profile),
            _ => None,
        }
    }

    /// Label used for rows whose column is NULL.
    pub fn null_key(self) -> &'static str {
        match self {
            // Failed before a target was picked (e.g. 400, no route).
            Self::Provider | Self::Model => "unrouted",
            // No recognisable User-Agent.
            Self::Client => "unknown",
            // A direct `provider/model` request, not a `hub/<profile>`.
            Self::Profile => "direct",
        }
    }
}

/// One bucket of [`Store::hourly_series`] / [`Store::daily_timeline`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SeriesPoint {
    /// Bucket start (unix ms). Hourly buckets start on the hour, daily ones at local midnight.
    pub ts_ms: i64,
    pub requests: u64,
    pub errors: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Cache read + write tokens.
    pub cached_tokens: u64,
    pub cost_usd: f64,
    pub saved_tokens: u64,
    pub saved_usd: f64,
}

/// One row of [`Store::breakdown_since`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BreakdownRow {
    /// Provider id, model id, client id or profile id ([`Dimension::null_key`] for NULL).
    pub key: String,
    /// Provider that served the model (`by=model` only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub requests: u64,
    pub errors: u64,
    pub fallbacks: u64,
    pub input: u64,
    pub output: u64,
    /// Cache read + write tokens.
    pub cached: u64,
    pub cost_usd: f64,
    pub saved_tokens: u64,
    pub saved_usd: f64,
    /// Median latency of successful requests (ms); `None` without successes.
    pub p50_ms: Option<u64>,
}

/// A single highlighted fact (see [`Insights`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Insight {
    pub key: String,
    /// Serving provider, for model insights.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub requests: u64,
    /// `requests / total requests in range` (0..1).
    pub share: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p50_ms: Option<u64>,
    pub saved_tokens: u64,
    pub saved_usd: f64,
}

/// Highlights for a range. Each is `None` when there is no data to support it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Insights {
    /// Lowest median latency among providers with at least
    /// [`FASTEST_MIN_SAMPLES`] successful requests.
    pub fastest_provider: Option<Insight>,
    pub most_used_provider: Option<Insight>,
    /// `key` is the model id, `provider` the provider that served it.
    pub most_used_model: Option<Insight>,
    /// Most active known client (tool).
    pub most_used_client: Option<Insight>,
    /// Client (tool) with the largest `saved_usd` (> 0).
    pub biggest_saver: Option<Insight>,
}

/// Minimum successful samples for a provider to qualify as "fastest".
pub const FASTEST_MIN_SAMPLES: usize = 5;

/// Traffic between one client and one provider/model (for the topology view).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RouteStat {
    /// Client id ("unknown" when not detected).
    pub client: String,
    /// `None` when the request failed before a target was picked.
    pub provider: Option<String>,
    pub model: Option<String>,
    pub requests: u64,
    pub errors: u64,
    pub fallbacks: u64,
    /// Input + output tokens.
    pub tokens: u64,
    pub last_seen_ms: i64,
}

/// One group of the window aggregate (provider, model, client, profile).
#[derive(Debug, Clone, Default)]
struct Cell {
    provider: Option<String>,
    model: Option<String>,
    client: Option<String>,
    profile: Option<String>,
    requests: u64,
    errors: u64,
    fallbacks: u64,
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    cost_usd: f64,
    saved_tokens: u64,
    saved_usd: f64,
    latency_sum: u64,
    last_ts: i64,
}

const ERR: &str = "(status >= 400 OR error IS NOT NULL)";
const OK: &str = "status < 400 AND error IS NULL";
const HOUR: i64 = 3_600_000;

/// '' (the rollup's stand-in for NULL) → None.
fn dim(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.is_empty())
}

fn cell_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Cell> {
    Ok(Cell {
        provider: dim(r.get(0)?),
        model: dim(r.get(1)?),
        client: dim(r.get(2)?),
        profile: dim(r.get(3)?),
        requests: to_u64(r.get(4)?),
        errors: to_u64(r.get(5)?),
        fallbacks: to_u64(r.get(6)?),
        input: to_u64(r.get(7)?),
        output: to_u64(r.get(8)?),
        cache_read: to_u64(r.get(9)?),
        cache_write: to_u64(r.get(10)?),
        cost_usd: r.get(11)?,
        saved_tokens: to_u64(r.get(12)?),
        saved_usd: r.get(13)?,
        latency_sum: to_u64(r.get(14)?),
        last_ts: r.get(15)?,
    })
}

/// Raw-ledger aggregate for `from_ms <= ts_ms < to_ms`.
fn raw_cells(conn: &Connection, from_ms: i64, to_ms: i64) -> Result<Vec<Cell>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT provider, model, client, profile,
                COUNT(*),
                SUM(CASE WHEN {ERR} THEN 1 ELSE 0 END),
                SUM(CASE WHEN attempts > 1 THEN 1 ELSE 0 END),
                SUM(input_tokens), SUM(output_tokens),
                SUM(cache_read_tokens), SUM(cache_write_tokens),
                SUM(cost_usd), SUM(squeeze_saved_tokens), SUM(saved_usd),
                SUM(latency_ms), MAX(ts_ms)
         FROM requests WHERE ts_ms >= ?1 AND ts_ms < ?2
         GROUP BY provider, model, client, profile"
    ))?;
    let rows = stmt.query_map([from_ms, to_ms], cell_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Aggregate cells for everything at or after `since_ms`: whole hours come
/// from the `usage_hourly` rollup, the partial first hour from the ledger.
/// Cells are not unique per key; callers sum them.
fn cells(conn: &Connection, since_ms: i64) -> Result<Vec<Cell>> {
    let since = since_ms.max(0);
    let edge = since.saturating_add(HOUR - 1) / HOUR * HOUR;
    let mut out = if edge > since {
        raw_cells(conn, since, edge)?
    } else {
        Vec::new()
    };
    let mut stmt = conn.prepare_cached(
        "SELECT provider, model, client, profile,
                SUM(requests), SUM(errors), SUM(fallbacks),
                SUM(input_tokens), SUM(output_tokens),
                SUM(cache_read_tokens), SUM(cache_write_tokens),
                SUM(cost_usd), SUM(saved_tokens), SUM(saved_usd),
                SUM(latency_sum), 0
         FROM usage_hourly WHERE hour_ms >= ?1
         GROUP BY provider, model, client, profile",
    )?;
    let rows = stmt.query_map([edge], cell_from_row)?;
    for c in rows {
        let c = c?;
        if c.requests > 0 {
            out.push(c);
        }
    }
    Ok(out)
}

/// 0-based nearest-rank index of percentile `p` (0..=1) among `n` sorted values.
pub(crate) fn rank(n: u64, p: f64) -> u64 {
    ((p * n as f64).ceil() as u64).clamp(1, n.max(1)) - 1
}

/// Nearest-rank percentile (`p` in 0..=1). Reorders `v`.
#[cfg(test)]
pub(crate) fn percentile(v: &mut [u64], p: f64) -> Option<u64> {
    if v.is_empty() {
        return None;
    }
    let r = rank(v.len() as u64, p) as usize;
    let (_, x, _) = v.select_nth_unstable(r);
    Some(*x)
}

/// Successful-request latency percentile, walking a partial index in latency
/// order. `keys` binds the `key_cols` equality filters (`IS`, so NULL works);
/// `n_ok` is the number of matching successful requests in the window.
fn latency_pct(
    conn: &Connection,
    index: &str,
    key_cols: &[&str],
    keys: &[Option<&str>],
    since_ms: i64,
    n_ok: u64,
    p: f64,
) -> Result<Option<u64>> {
    if n_ok == 0 {
        return Ok(None);
    }
    let mut filter = String::new();
    for (i, col) in key_cols.iter().enumerate() {
        filter.push_str(&format!("{col} IS ?{} AND ", i + 3));
    }
    let sql = format!(
        "SELECT latency_ms FROM requests INDEXED BY {index}
         WHERE {filter}ts_ms >= ?1 AND {OK}
         ORDER BY latency_ms LIMIT 1 OFFSET ?2"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let offset = i64::try_from(rank(n_ok, p)).unwrap_or(i64::MAX);
    let mut params: Vec<&dyn rusqlite::ToSql> = vec![&since_ms, &offset];
    for k in keys {
        params.push(k);
    }
    let v: Option<i64> = stmt.query_row(params.as_slice(), |r| r.get(0)).optional()?;
    Ok(v.map(to_u64))
}

fn ratio(a: u64, b: u64) -> f64 {
    if b == 0 {
        0.0
    } else {
        a as f64 / b as f64
    }
}

#[derive(Default, Clone)]
struct Agg {
    requests: u64,
    errors: u64,
    fallbacks: u64,
    input: u64,
    output: u64,
    cached: u64,
    cost_usd: f64,
    saved_tokens: u64,
    saved_usd: f64,
}

impl Agg {
    /// Successful requests.
    fn ok(&self) -> u64 {
        self.requests - self.errors.min(self.requests)
    }

    fn add(&mut self, c: &Cell) {
        self.requests += c.requests;
        self.errors += c.errors;
        self.fallbacks += c.fallbacks;
        self.input += c.input;
        self.output += c.output;
        self.cached += c.cache_read + c.cache_write;
        self.cost_usd += c.cost_usd;
        self.saved_tokens += c.saved_tokens;
        self.saved_usd += c.saved_usd;
    }
}

/// Group cells by an optional key, keeping first-seen order irrelevant
/// (callers sort).
fn group_by<'a, K: std::hash::Hash + Eq>(
    cells: &'a [Cell],
    key: impl Fn(&'a Cell) -> K,
) -> HashMap<K, Agg> {
    let mut m: HashMap<K, Agg> = HashMap::new();
    for c in cells {
        m.entry(key(c)).or_default().add(c);
    }
    m
}

fn top_by<K: Clone + Ord>(m: &HashMap<K, Agg>, metric: impl Fn(&Agg) -> f64) -> Option<(K, &Agg)> {
    m.iter()
        .filter(|(_, a)| metric(a) > 0.0)
        // Highest metric; ties → smallest key, so results are deterministic.
        .max_by(|(ka, a), (kb, b)| {
            metric(a)
                .partial_cmp(&metric(b))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| kb.cmp(ka))
        })
        .map(|(k, a)| (k.clone(), a))
}

fn insight(key: String, a: &Agg, total: u64) -> Insight {
    Insight {
        key,
        provider: None,
        requests: a.requests,
        share: ratio(a.requests, total),
        p50_ms: None,
        saved_tokens: a.saved_tokens,
        saved_usd: a.saved_usd,
    }
}

impl Store {
    /// Totals (with cache tokens, latency percentiles, error and fallback
    /// rates) and insights for requests at or after `since_ms`.
    pub fn summary_since(&self, since_ms: i64) -> Result<(Stats, Insights)> {
        let conn = self.conn.lock();
        let cells = cells(&conn, since_ms)?;

        let mut s = Stats::default();
        let mut latency_sum = 0u64;
        for c in &cells {
            s.requests += c.requests;
            s.errors += c.errors;
            s.fallbacks += c.fallbacks;
            s.input_tokens += c.input;
            s.output_tokens += c.output;
            s.cache_read_tokens += c.cache_read;
            s.cache_write_tokens += c.cache_write;
            s.cost_usd += c.cost_usd;
            s.saved_tokens += c.saved_tokens;
            s.saved_usd += c.saved_usd;
            latency_sum += c.latency_sum;
        }
        s.cached_tokens = s.cache_read_tokens + s.cache_write_tokens;
        s.avg_latency_ms = if s.requests == 0 {
            0.0
        } else {
            latency_sum as f64 / s.requests as f64
        };
        s.error_rate = ratio(s.errors, s.requests);
        s.fallback_rate = ratio(s.fallbacks, s.requests);
        let n_ok = s.requests - s.errors.min(s.requests);
        let global = |p| {
            latency_pct(
                &conn,
                "idx_requests_ok_latency",
                &[],
                &[],
                since_ms,
                n_ok,
                p,
            )
        };
        s.p50_latency_ms = global(0.50)?.unwrap_or(0);
        s.p95_latency_ms = global(0.95)?.unwrap_or(0);

        let named: HashMap<String, Agg> = group_by(&cells, |c| c.provider.clone())
            .into_iter()
            .filter_map(|(k, a)| k.map(|k| (k, a)))
            .collect();
        let mut provs: Vec<ProviderStat> = named
            .iter()
            .map(|(p, a)| ProviderStat {
                provider: p.clone(),
                requests: a.requests,
                errors: a.errors,
                input_tokens: a.input,
                output_tokens: a.output,
                cost_usd: a.cost_usd,
            })
            .collect();
        provs.sort_by(|a, b| {
            b.requests
                .cmp(&a.requests)
                .then_with(|| a.provider.cmp(&b.provider))
        });
        s.by_provider = provs;

        // ---- insights
        let total = s.requests;
        let mut ins = Insights {
            most_used_provider: top_by(&named, |a| a.requests as f64)
                .map(|(k, a)| insight(k, a, total)),
            ..Default::default()
        };

        let mut fastest: Option<(u64, &String)> = None;
        for (p, a) in &named {
            if a.ok() < FASTEST_MIN_SAMPLES as u64 {
                continue;
            }
            let pct = latency_pct(
                &conn,
                "idx_requests_ok_provider",
                &["provider"],
                &[Some(p.as_str())],
                since_ms,
                a.ok(),
                0.5,
            )?;
            if let Some(m) = pct {
                if fastest.is_none_or(|(bm, bp)| (m, p) < (bm, bp)) {
                    fastest = Some((m, p));
                }
            }
        }
        ins.fastest_provider = fastest.map(|(m, p)| Insight {
            p50_ms: Some(m),
            ..insight(p.clone(), &named[p], total)
        });
        drop(conn);

        let models: HashMap<(String, String), Agg> =
            group_by(&cells, |c| c.model.clone().zip(c.provider.clone()))
                .into_iter()
                .filter_map(|(k, a)| k.map(|k| (k, a)))
                .collect();
        ins.most_used_model = top_by(&models, |a| a.requests as f64).map(|((m, p), a)| Insight {
            provider: Some(p),
            ..insight(m, a, total)
        });

        let clients: HashMap<String, Agg> = group_by(&cells, |c| c.client.clone())
            .into_iter()
            .filter_map(|(k, a)| k.map(|k| (k, a)))
            .collect();
        ins.most_used_client =
            top_by(&clients, |a| a.requests as f64).map(|(k, a)| insight(k, a, total));
        ins.biggest_saver = top_by(&clients, |a| a.saved_usd).map(|(k, a)| insight(k, a, total));

        Ok((s, ins))
    }

    /// Per-dimension usage rows, most requests first.
    pub fn breakdown_since(&self, since_ms: i64, by: Dimension) -> Result<Vec<BreakdownRow>> {
        let conn = self.conn.lock();
        let cells = cells(&conn, since_ms)?;
        let groups = group_by(&cells, |c| match by {
            Dimension::Provider => (c.provider.clone(), None),
            Dimension::Model => (c.model.clone(), c.provider.clone()),
            Dimension::Client => (c.client.clone(), None),
            Dimension::Profile => (c.profile.clone(), None),
        });
        let mut rows = Vec::with_capacity(groups.len());
        for ((key, provider), a) in groups {
            let p50_ms = match by {
                Dimension::Provider => latency_pct(
                    &conn,
                    "idx_requests_ok_provider",
                    &["provider"],
                    &[key.as_deref()],
                    since_ms,
                    a.ok(),
                    0.5,
                )?,
                Dimension::Model => latency_pct(
                    &conn,
                    "idx_requests_ok_model",
                    &["provider", "model"],
                    &[provider.as_deref(), key.as_deref()],
                    since_ms,
                    a.ok(),
                    0.5,
                )?,
                Dimension::Client => latency_pct(
                    &conn,
                    "idx_requests_ok_client",
                    &["client"],
                    &[key.as_deref()],
                    since_ms,
                    a.ok(),
                    0.5,
                )?,
                Dimension::Profile => latency_pct(
                    &conn,
                    "idx_requests_ok_profile",
                    &["profile"],
                    &[key.as_deref()],
                    since_ms,
                    a.ok(),
                    0.5,
                )?,
            };
            rows.push(BreakdownRow {
                key: key.unwrap_or_else(|| by.null_key().to_owned()),
                provider: if by == Dimension::Model {
                    provider
                } else {
                    None
                },
                requests: a.requests,
                errors: a.errors,
                fallbacks: a.fallbacks,
                input: a.input,
                output: a.output,
                cached: a.cached,
                cost_usd: a.cost_usd,
                saved_tokens: a.saved_tokens,
                saved_usd: a.saved_usd,
                p50_ms,
            });
        }
        drop(conn);
        rows.sort_by(|a, b| {
            b.requests
                .cmp(&a.requests)
                .then_with(|| a.key.cmp(&b.key))
                .then_with(|| a.provider.cmp(&b.provider))
        });
        Ok(rows)
    }

    /// Client → provider/model traffic at or after `since_ms`, busiest first.
    /// Reads the ledger directly: meant for short windows (minutes).
    pub fn routes_since(&self, since_ms: i64) -> Result<Vec<RouteStat>> {
        let cells = {
            let conn = self.conn.lock();
            raw_cells(&conn, since_ms, i64::MAX)?
        };
        let mut m: HashMap<(String, Option<String>, Option<String>), RouteStat> = HashMap::new();
        for c in &cells {
            let client = c
                .client
                .clone()
                .unwrap_or_else(|| Dimension::Client.null_key().to_owned());
            let e = m
                .entry((client.clone(), c.provider.clone(), c.model.clone()))
                .or_insert_with(|| RouteStat {
                    client,
                    provider: c.provider.clone(),
                    model: c.model.clone(),
                    ..Default::default()
                });
            e.requests += c.requests;
            e.errors += c.errors;
            e.fallbacks += c.fallbacks;
            e.tokens += c.input + c.output;
            e.last_seen_ms = e.last_seen_ms.max(c.last_ts);
        }
        let mut out: Vec<RouteStat> = m.into_values().collect();
        out.sort_by(|a, b| {
            b.requests
                .cmp(&a.requests)
                .then_with(|| a.client.cmp(&b.client))
                .then_with(|| a.provider.cmp(&b.provider))
                .then_with(|| a.model.cmp(&b.model))
        });
        Ok(out)
    }

    /// `hours` hourly buckets starting at `start_ms` (zero-filled, oldest
    /// first). Reads the rollup, whose buckets are UTC hours: `start_ms`
    /// should be on the hour (true for whole-hour time zone offsets).
    pub fn hourly_series(&self, start_ms: i64, hours: u32) -> Result<Vec<SeriesPoint>> {
        let mut out: Vec<SeriesPoint> = (0..i64::from(hours))
            .map(|i| SeriesPoint {
                ts_ms: start_ms + i * HOUR,
                ..Default::default()
            })
            .collect();
        if hours == 0 {
            return Ok(out);
        }
        let end = start_ms + i64::from(hours) * HOUR;
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(&series_sql(
            "(hour_ms - ?1) / 3600000",
            "hour_ms >= ?1 AND hour_ms < ?2",
        ))?;
        let mut rows = stmt.query([start_ms, end])?;
        while let Some(r) = rows.next()? {
            let b: i64 = r.get(0)?;
            if let Some(p) = usize::try_from(b).ok().and_then(|i| out.get_mut(i)) {
                fill_point(p, r)?;
            }
        }
        Ok(out)
    }

    /// One bucket per local day from `start` to today (zero-filled, oldest first).
    pub fn daily_timeline(&self, start: Date) -> Result<Vec<SeriesPoint>> {
        let today = local_today();
        let tz = TimeZone::system();
        let mut out = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut d = start;
        while d <= today {
            let ts_ms = d
                .to_zoned(tz.clone())
                .map(|z| z.timestamp().as_millisecond())
                .unwrap_or(0);
            index.insert(d.to_string(), out.len());
            out.push(SeriesPoint {
                ts_ms,
                ..Default::default()
            });
            match d.tomorrow() {
                Ok(n) => d = n,
                Err(_) => break,
            }
        }
        if out.is_empty() {
            return Ok(out);
        }
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(&series_sql("day", "day >= ?1"))?;
        let mut rows = stmt.query([start.to_string()])?;
        while let Some(r) = rows.next()? {
            let day = r.get_ref(0)?.as_str().map_err(text_err)?;
            if let Some(&i) = index.get(day) {
                fill_point(&mut out[i], r)?;
            }
        }
        Ok(out)
    }

    /// Local date of the oldest logged request, if any.
    pub fn first_day(&self) -> Result<Option<Date>> {
        let conn = self.conn.lock();
        let day: Option<String> =
            conn.query_row("SELECT MIN(day) FROM usage_hourly", [], |r| r.get(0))?;
        Ok(day.and_then(|d| d.parse().ok()))
    }
}

fn text_err(e: rusqlite::types::FromSqlError) -> crate::StoreError {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)).into()
}

fn series_sql(bucket: &str, filter: &str) -> String {
    format!(
        "SELECT {bucket} AS b, SUM(requests), SUM(errors),
                SUM(input_tokens), SUM(output_tokens),
                SUM(cache_read_tokens + cache_write_tokens),
                SUM(cost_usd), SUM(saved_tokens), SUM(saved_usd)
         FROM usage_hourly WHERE {filter} GROUP BY b"
    )
}

fn fill_point(p: &mut SeriesPoint, r: &rusqlite::Row<'_>) -> rusqlite::Result<()> {
    p.requests = to_u64(r.get(1)?);
    p.errors = to_u64(r.get(2)?);
    p.input_tokens = to_u64(r.get(3)?);
    p.output_tokens = to_u64(r.get(4)?);
    p.cached_tokens = to_u64(r.get(5)?);
    p.cost_usd = r.get(6)?;
    p.saved_tokens = to_u64(r.get(7)?);
    p.saved_usd = r.get(8)?;
    Ok(())
}

/// `today - (days - 1)`: the first day of an N-day window ending today.
pub fn window_start(days: u32) -> Date {
    let today = local_today();
    today
        .checked_sub((i64::from(days.max(1)) - 1).days())
        .unwrap_or(today)
}
