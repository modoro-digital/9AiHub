//! Usage analytics endpoints (`docs/admin-api.md`): `/api/stats`,
//! `/api/usage/breakdown`, `/api/topology`, and the `flow` SSE payload.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_store::{Dimension, RequestLog, RouteStat, StoreError};
use jiff::civil::Date;
use jiff::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::admin::store_err;
use crate::state::AppState;
use crate::util::{api_error, now_ms};

type St = State<Arc<AppState>>;

const HOUR: i64 = 3_600_000;
const RANGES: &str = "today, 24h, 7d, 30d, 90d or all";
/// Longest daily series `range=all` returns.
const MAX_ALL_DAYS: i64 = 3660;

#[derive(Deserialize)]
pub struct RangeQuery {
    range: Option<String>,
    by: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Timeline {
    /// `hours` buckets from `start_ms`.
    Hourly { start_ms: i64, hours: u32 },
    /// One bucket per local day from `start`.
    Daily { start: Date },
}

#[derive(Debug, Clone, PartialEq)]
struct RangeSpec {
    since_ms: i64,
    /// Length of the legacy `series` (DailyPoint[], days ending today).
    series_days: u32,
    timeline: Timeline,
}

fn local_midnight_ms(day: Date) -> i64 {
    day.to_zoned(jiff::tz::TimeZone::system())
        .map(|z| z.timestamp().as_millisecond())
        .unwrap_or(0)
}

/// Resolve a `range` name at `now_ms`. `first_day` is the oldest logged day
/// (for `all`).
fn resolve(range: &str, now_ms: i64, first_day: Option<Date>) -> Option<RangeSpec> {
    let today = jiff::Timestamp::from_millisecond(now_ms)
        .ok()?
        .to_zoned(jiff::tz::TimeZone::system())
        .date();
    let days_back = |n: u32| {
        today
            .checked_sub((i64::from(n) - 1).days())
            .unwrap_or(today)
    };
    let daily = |n: u32| {
        let start = days_back(n);
        RangeSpec {
            since_ms: local_midnight_ms(start),
            series_days: n,
            timeline: Timeline::Daily { start },
        }
    };
    Some(match range {
        "today" => {
            let since = local_midnight_ms(today);
            let hours = u32::try_from((now_ms - since).max(0) / HOUR + 1).unwrap_or(24);
            RangeSpec {
                since_ms: since,
                series_days: 1,
                timeline: Timeline::Hourly {
                    start_ms: since,
                    hours,
                },
            }
        }
        "24h" => {
            let hour = now_ms.div_euclid(HOUR) * HOUR;
            RangeSpec {
                since_ms: now_ms - 24 * HOUR,
                series_days: 2,
                timeline: Timeline::Hourly {
                    start_ms: hour - 23 * HOUR,
                    hours: 24,
                },
            }
        }
        "7d" => daily(7),
        "30d" => daily(30),
        "90d" => daily(90),
        "all" => {
            let first = first_day.unwrap_or(today).min(today);
            let span = (first.until(today).ok()?.get_days() as i64 + 1).clamp(1, MAX_ALL_DAYS);
            let start = days_back(u32::try_from(span).unwrap_or(1));
            RangeSpec {
                since_ms: 0,
                series_days: u32::try_from(span).unwrap_or(1),
                timeline: Timeline::Daily { start },
            }
        }
        _ => return None,
    })
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, StoreError> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(store_err(e)),
        Err(e) => Err(api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

fn bad_range() -> Response {
    api_error(StatusCode::BAD_REQUEST, format!("range must be {RANGES}"))
}

/// `GET /api/stats?range=…`
pub async fn stats(State(st): St, Query(q): Query<RangeQuery>) -> Response {
    let range = q.range.unwrap_or_else(|| "today".into());
    let store = st.store.clone();
    let now = now_ms();
    let res = blocking(move || {
        let first = if range == "all" {
            store.first_day()?
        } else {
            None
        };
        let Some(spec) = resolve(&range, now, first) else {
            return Ok(None);
        };
        let (stats, insights) = store.summary_since(spec.since_ms)?;
        let series = store.daily_series(spec.series_days)?;
        let (bucket, timeline) = match spec.timeline {
            Timeline::Hourly { start_ms, hours } => ("hour", store.hourly_series(start_ms, hours)?),
            Timeline::Daily { start } => ("day", store.daily_timeline(start)?),
        };
        Ok(Some(json!({
            "range": range,
            "since_ms": spec.since_ms,
            "stats": stats,
            "series": series,
            "bucket": bucket,
            "timeline": timeline,
            "insights": insights,
        })))
    })
    .await;
    match res {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => bad_range(),
        Err(r) => r,
    }
}

/// `GET /api/usage/breakdown?range=…&by=provider|model|client|profile`
pub async fn breakdown(State(st): St, Query(q): Query<RangeQuery>) -> Response {
    let range = q.range.unwrap_or_else(|| "today".into());
    let by_s = q.by.unwrap_or_else(|| "provider".into());
    let Some(by) = Dimension::parse(&by_s) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "by must be provider, model, client or profile",
        );
    };
    let Some(spec) = resolve(&range, now_ms(), None) else {
        return bad_range();
    };
    let store = st.store.clone();
    match blocking(move || store.breakdown_since(spec.since_ms, by)).await {
        Ok(rows) => Json(json!({"range": range, "by": by_s, "rows": rows})).into_response(),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
pub struct WindowQuery {
    window: Option<String>,
}

/// `15m`, `90s`, `2h` → seconds (10 s ..= 24 h).
fn parse_window(s: &str) -> Option<i64> {
    let s = s.trim();
    let (num, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit())?);
    let n: i64 = num.parse().ok()?;
    let secs = match unit {
        "s" => n,
        "m" => n.checked_mul(60)?,
        "h" => n.checked_mul(3600)?,
        _ => return None,
    };
    (10..=86_400).contains(&secs).then_some(secs)
}

#[derive(Serialize, Default, Debug, PartialEq)]
struct NodeModel {
    model: String,
    requests: u64,
}

#[derive(Serialize, Debug, PartialEq)]
struct TopoNode {
    /// `client:<id>`, `hub` or `provider:<id>`.
    id: String,
    kind: &'static str,
    /// Client id, provider id or "hub".
    key: String,
    requests: u64,
    errors: u64,
    fallbacks: u64,
    tokens: u64,
    last_seen_ms: i64,
    /// Providers only: models served, busiest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    models: Vec<NodeModel>,
}

#[derive(Serialize, Debug, PartialEq)]
struct TopoEdge {
    source: String,
    target: String,
    requests: u64,
    errors: u64,
    fallbacks: u64,
    tokens: u64,
    last_seen_ms: i64,
}

fn node(id: String, kind: &'static str, key: String) -> TopoNode {
    TopoNode {
        id,
        kind,
        key,
        requests: 0,
        errors: 0,
        fallbacks: 0,
        tokens: 0,
        last_seen_ms: 0,
        models: Vec::new(),
    }
}

fn bump(n: &mut TopoNode, r: &RouteStat) {
    n.requests += r.requests;
    n.errors += r.errors;
    n.fallbacks += r.fallbacks;
    n.tokens += r.tokens;
    n.last_seen_ms = n.last_seen_ms.max(r.last_seen_ms);
}

/// Nodes (clients, the hub, providers) and edges (client → hub, hub →
/// provider) from route stats. Clients and providers are busiest first.
fn topology(routes: &[RouteStat]) -> (Vec<TopoNode>, Vec<TopoEdge>) {
    let mut hub = node("hub".into(), "hub", "hub".into());
    let mut clients: BTreeMap<String, TopoNode> = BTreeMap::new();
    let mut providers: BTreeMap<String, TopoNode> = BTreeMap::new();
    let mut models: BTreeMap<(String, String), u64> = BTreeMap::new();
    for r in routes {
        bump(&mut hub, r);
        bump(
            clients.entry(r.client.clone()).or_insert_with(|| {
                node(format!("client:{}", r.client), "client", r.client.clone())
            }),
            r,
        );
        if let Some(p) = &r.provider {
            bump(
                providers
                    .entry(p.clone())
                    .or_insert_with(|| node(format!("provider:{p}"), "provider", p.clone())),
                r,
            );
            if let Some(m) = &r.model {
                *models.entry((p.clone(), m.clone())).or_default() += r.requests;
            }
        }
    }
    for ((p, m), n) in models {
        if let Some(pn) = providers.get_mut(&p) {
            pn.models.push(NodeModel {
                model: m,
                requests: n,
            });
        }
    }
    let busiest =
        |a: &TopoNode, b: &TopoNode| b.requests.cmp(&a.requests).then_with(|| a.key.cmp(&b.key));
    let mut cl: Vec<TopoNode> = clients.into_values().collect();
    cl.sort_by(busiest);
    let mut pr: Vec<TopoNode> = providers.into_values().collect();
    pr.sort_by(busiest);
    for p in &mut pr {
        p.models.sort_by(|a, b| {
            b.requests
                .cmp(&a.requests)
                .then_with(|| a.model.cmp(&b.model))
        });
    }
    let edge = |source: &str, target: &str, n: &TopoNode| TopoEdge {
        source: source.into(),
        target: target.into(),
        requests: n.requests,
        errors: n.errors,
        fallbacks: n.fallbacks,
        tokens: n.tokens,
        last_seen_ms: n.last_seen_ms,
    };
    let mut edges: Vec<TopoEdge> = cl.iter().map(|c| edge(&c.id, "hub", c)).collect();
    edges.extend(pr.iter().map(|p| edge("hub", &p.id, p)));
    let mut nodes = cl;
    nodes.push(hub);
    nodes.extend(pr);
    (nodes, edges)
}

/// `GET /api/topology?window=15m`
pub async fn topology_view(State(st): St, Query(q): Query<WindowQuery>) -> Response {
    let window = q.window.unwrap_or_else(|| "15m".into());
    let Some(secs) = parse_window(&window) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "window must look like 90s, 15m or 2h (10 s to 24 h)",
        );
    };
    let now = now_ms();
    let since = now - secs * 1000;
    let store = st.store.clone();
    match blocking(move || store.routes_since(since)).await {
        Ok(routes) => {
            let (nodes, edges) = topology(&routes);
            Json(json!({
                "window": window,
                "window_s": secs,
                "since_ms": since,
                "generated_ms": now,
                "nodes": nodes,
                "edges": edges,
            }))
            .into_response()
        }
        Err(r) => r,
    }
}

/// Payload of the `flow` SSE event: one finished request as an edge traversal.
#[derive(Serialize, Debug, PartialEq)]
pub struct FlowEvent<'a> {
    pub id: &'a str,
    pub ts_ms: i64,
    /// Client id, "unknown" when not detected.
    pub client: &'a str,
    pub requested_model: &'a str,
    /// `None` when the request failed before a target was picked.
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
    pub status: u16,
    /// Status < 400 and no error.
    pub ok: bool,
    /// More than one upstream attempt.
    pub fallback: bool,
    pub attempts: u32,
    pub latency_ms: u64,
    /// Input + output tokens.
    pub tokens: u64,
    pub cost_usd: f64,
}

pub fn flow_of(log: &RequestLog) -> FlowEvent<'_> {
    FlowEvent {
        id: &log.id,
        ts_ms: log.ts_ms,
        client: log.client.as_deref().unwrap_or("unknown"),
        requested_model: &log.requested_model,
        provider: log.provider.as_deref(),
        model: log.model.as_deref(),
        status: log.status,
        ok: log.status < 400 && log.error.is_none(),
        fallback: log.attempts > 1,
        attempts: log.attempts,
        latency_ms: log.latency_ms,
        tokens: log.input_tokens + log.output_tokens,
        cost_usd: log.cost_usd,
    }
}

/// `GET /api/usage/keys?range=…`: usage per hub-issued key (ADR-008), from
/// the per-key hourly rollup. Keys without traffic in the range are included
/// with zeros so the table can list every key.
pub async fn by_key(State(st): St, Query(q): Query<RangeQuery>) -> Response {
    let range = q.range.as_deref().unwrap_or("today");
    let store = st.store.clone();
    let first = match blocking(move || store.first_day()).await {
        Ok(f) => f,
        Err(r) => return r,
    };
    let Some(spec) = resolve(range, crate::util::now_ms(), first) else {
        return bad_range();
    };
    let store = st.store.clone();
    let res = blocking(move || {
        let usage = store.key_usage_since(spec.since_ms)?;
        let keys = store.list_keys(None)?;
        let users: std::collections::HashMap<String, String> = store
            .list_users()?
            .into_iter()
            .map(|u| (u.id, u.username))
            .collect();
        Ok((usage, keys, users))
    })
    .await;
    let (usage, keys, users) = match res {
        Ok(v) => v,
        Err(r) => return r,
    };
    let mut rows: Vec<serde_json::Value> = keys
        .iter()
        .map(|k| {
            let u = usage.get(&k.id).copied().unwrap_or_default();
            serde_json::json!({
                "key_id": k.id,
                "name": k.name,
                "prefix": k.prefix,
                "username": k.user_id.as_ref().and_then(|id| users.get(id)),
                "revoked": k.revoked_at_ms.is_some(),
                "usage": u,
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        let t = |v: &serde_json::Value| {
            v["usage"]["input_tokens"].as_u64().unwrap_or(0)
                + v["usage"]["output_tokens"].as_u64().unwrap_or(0)
        };
        t(b).cmp(&t(a))
    });
    Json(serde_json::json!({ "range": range, "rows": rows })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now_local(y: i16, m: i8, d: i8, h: i8) -> i64 {
        jiff::civil::date(y, m, d)
            .at(h, 30, 0, 0)
            .to_zoned(jiff::tz::TimeZone::system())
            .unwrap()
            .timestamp()
            .as_millisecond()
    }

    #[test]
    fn ranges_resolve() {
        let now = now_local(2026, 12, 21, 13);
        let today = resolve("today", now, None).unwrap();
        assert_eq!(today.series_days, 1);
        match today.timeline {
            Timeline::Hourly { start_ms, hours } => {
                assert_eq!(start_ms, today.since_ms);
                assert_eq!(hours, 14);
            }
            t => panic!("{t:?}"),
        }
        let h24 = resolve("24h", now, None).unwrap();
        assert_eq!(h24.since_ms, now - 24 * HOUR);
        assert!(matches!(h24.timeline, Timeline::Hourly { hours: 24, .. }));
        let d7 = resolve("7d", now, None).unwrap();
        assert_eq!(d7.series_days, 7);
        assert_eq!(
            d7.timeline,
            Timeline::Daily {
                start: jiff::civil::date(2026, 12, 15)
            }
        );
        assert_eq!(resolve("90d", now, None).unwrap().series_days, 90);
        let all = resolve("all", now, Some(jiff::civil::date(2026, 12, 1))).unwrap();
        assert_eq!(all.since_ms, 0);
        assert_eq!(all.series_days, 21);
        assert_eq!(resolve("all", now, None).unwrap().series_days, 1);
        assert!(resolve("1y", now, None).is_none());
    }

    #[test]
    fn windows_parse() {
        assert_eq!(parse_window("15m"), Some(900));
        assert_eq!(parse_window("90s"), Some(90));
        assert_eq!(parse_window("2h"), Some(7200));
        assert_eq!(parse_window("24h"), Some(86_400));
        for bad in [
            "",
            "m",
            "15",
            "5s",
            "25h",
            "15x",
            "-1m",
            "99999999999999999999m",
        ] {
            assert_eq!(parse_window(bad), None, "{bad}");
        }
    }

    #[test]
    fn topology_builds_nodes_and_edges() {
        let r = |client: &str, provider: Option<&str>, model: &str, requests: u64, errors: u64| {
            RouteStat {
                client: client.into(),
                provider: provider.map(Into::into),
                model: provider.map(|_| model.into()),
                requests,
                errors,
                fallbacks: errors,
                tokens: requests * 10,
                last_seen_ms: requests as i64,
            }
        };
        let routes = vec![
            r("claude-code", Some("anthropic"), "sonnet", 5, 0),
            r("claude-code", Some("openrouter"), "deepseek", 2, 1),
            r("codex", Some("anthropic"), "opus", 1, 0),
            r("codex", None, "", 1, 1),
        ];
        let (nodes, edges) = topology(&routes);
        let ids: Vec<_> = nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "client:claude-code",
                "client:codex",
                "hub",
                "provider:anthropic",
                "provider:openrouter"
            ]
        );
        let hub = &nodes[2];
        assert_eq!((hub.requests, hub.errors), (9, 2));
        let anth = &nodes[3];
        assert_eq!(anth.requests, 6);
        assert_eq!(
            anth.models[0],
            NodeModel {
                model: "sonnet".into(),
                requests: 5
            }
        );
        assert_eq!(edges.len(), 4);
        assert_eq!(edges[0].source, "client:claude-code");
        assert_eq!(edges[0].target, "hub");
        assert_eq!(edges[0].requests, 7);
        assert_eq!(edges[1].requests, 2);
        assert_eq!(edges[1].errors, 1);
        assert_eq!(edges[2].target, "provider:anthropic");
        assert_eq!(edges[2].last_seen_ms, 5);
        assert!(topology(&[]).1.is_empty());
    }

    #[test]
    fn flow_event_shape() {
        let log = RequestLog {
            id: "r1".into(),
            status: 200,
            attempts: 2,
            input_tokens: 10,
            output_tokens: 5,
            provider: Some("groq".into()),
            ..Default::default()
        };
        let f = flow_of(&log);
        assert_eq!(f.client, "unknown");
        assert!(f.ok && f.fallback);
        assert_eq!(f.tokens, 15);
        let bad = RequestLog {
            status: 200,
            error: Some("cut".into()),
            ..Default::default()
        };
        assert!(!flow_of(&bad).ok);
    }
}
