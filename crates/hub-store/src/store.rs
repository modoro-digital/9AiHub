//! SQLite usage ledger and account table.

use crate::{Account, DailyPoint, ProviderStat, RequestLog, Result, Stats, Store, StoreError};
use jiff::{civil::Date, tz::TimeZone, Timestamp, ToSpan};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Schema migrations; index `i` brings the schema to `user_version = i + 1`.
/// Never edit an entry once released: append a new one.
const MIGRATIONS: &[&str] = &[
    // v1: request ledger + accounts.
    r#"
    CREATE TABLE IF NOT EXISTS requests (
        id                   TEXT PRIMARY KEY,
        ts_ms                INTEGER NOT NULL,
        day                  TEXT NOT NULL,
        client_format        TEXT NOT NULL,
        client               TEXT,
        requested_model      TEXT NOT NULL,
        provider             TEXT,
        model                TEXT,
        account_id           TEXT,
        profile              TEXT,
        tier                 TEXT,
        status               INTEGER NOT NULL,
        stream               INTEGER NOT NULL,
        latency_ms           INTEGER NOT NULL,
        ttft_ms              INTEGER,
        input_tokens         INTEGER NOT NULL DEFAULT 0,
        output_tokens        INTEGER NOT NULL DEFAULT 0,
        cache_read_tokens    INTEGER NOT NULL DEFAULT 0,
        cache_write_tokens   INTEGER NOT NULL DEFAULT 0,
        cost_usd             REAL NOT NULL DEFAULT 0,
        squeeze_saved_tokens INTEGER NOT NULL DEFAULT 0,
        saved_usd            REAL NOT NULL DEFAULT 0,
        attempts             INTEGER NOT NULL DEFAULT 1,
        route_reason         TEXT NOT NULL DEFAULT '',
        error                TEXT
    );
    CREATE INDEX IF NOT EXISTS idx_requests_ts ON requests(ts_ms);
    CREATE INDEX IF NOT EXISTS idx_requests_provider ON requests(provider);
    CREATE INDEX IF NOT EXISTS idx_requests_day ON requests(day);

    CREATE TABLE IF NOT EXISTS accounts (
        id            TEXT PRIMARY KEY,
        provider      TEXT NOT NULL,
        label         TEXT NOT NULL,
        enabled       INTEGER NOT NULL DEFAULT 1,
        base_url      TEXT,
        created_at_ms INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_accounts_provider ON accounts(provider);
    "#,
];

/// Today in the system time zone.
pub(crate) fn local_today() -> Date {
    jiff::Zoned::now().date()
}

/// Local calendar date (YYYY-MM-DD) for a unix-ms timestamp.
pub(crate) fn local_day(ts_ms: i64) -> String {
    match Timestamp::from_millisecond(ts_ms) {
        Ok(ts) => ts.to_zoned(TimeZone::system()).date().to_string(),
        Err(_) => "1970-01-01".into(),
    }
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let target = MIGRATIONS.len() as i64;
    if current > target {
        return Err(StoreError::Config(format!(
            "database schema v{current} is newer than this build (v{target}); upgrade 9AIHub"
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn row_to_log(r: &Row<'_>) -> rusqlite::Result<RequestLog> {
    Ok(RequestLog {
        id: r.get("id")?,
        ts_ms: r.get("ts_ms")?,
        client_format: r.get("client_format")?,
        client: r.get("client")?,
        requested_model: r.get("requested_model")?,
        provider: r.get("provider")?,
        model: r.get("model")?,
        account_id: r.get("account_id")?,
        profile: r.get("profile")?,
        tier: r.get("tier")?,
        status: u16::try_from(r.get::<_, i64>("status")?).unwrap_or(0),
        stream: r.get::<_, i64>("stream")? != 0,
        latency_ms: to_u64(r.get("latency_ms")?),
        ttft_ms: r.get::<_, Option<i64>>("ttft_ms")?.map(to_u64),
        input_tokens: to_u64(r.get("input_tokens")?),
        output_tokens: to_u64(r.get("output_tokens")?),
        cache_read_tokens: to_u64(r.get("cache_read_tokens")?),
        cache_write_tokens: to_u64(r.get("cache_write_tokens")?),
        cost_usd: r.get("cost_usd")?,
        squeeze_saved_tokens: to_u64(r.get("squeeze_saved_tokens")?),
        saved_usd: r.get("saved_usd")?,
        attempts: u32::try_from(r.get::<_, i64>("attempts")?).unwrap_or(0),
        route_reason: r.get("route_reason")?,
        error: r.get("error")?,
    })
}

fn row_to_account(r: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get("id")?,
        provider: r.get("provider")?,
        label: r.get("label")?,
        enabled: r.get::<_, i64>("enabled")? != 0,
        base_url: r.get("base_url")?,
        created_at_ms: r.get("created_at_ms")?,
    })
}

const ERROR_COND: &str = "(status >= 400 OR error IS NOT NULL)";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn insert_request(&self, log: &RequestLog) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR REPLACE INTO requests (
                id, ts_ms, day, client_format, client, requested_model, provider, model,
                account_id, profile, tier, status, stream, latency_ms, ttft_ms,
                input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                cost_usd, squeeze_saved_tokens, saved_usd, attempts, route_reason, error
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                      ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
            params![
                log.id,
                log.ts_ms,
                local_day(log.ts_ms),
                log.client_format,
                log.client,
                log.requested_model,
                log.provider,
                log.model,
                log.account_id,
                log.profile,
                log.tier,
                i64::from(log.status),
                i64::from(log.stream),
                to_i64(log.latency_ms),
                log.ttft_ms.map(to_i64),
                to_i64(log.input_tokens),
                to_i64(log.output_tokens),
                to_i64(log.cache_read_tokens),
                to_i64(log.cache_write_tokens),
                log.cost_usd,
                to_i64(log.squeeze_saved_tokens),
                log.saved_usd,
                i64::from(log.attempts),
                log.route_reason,
                log.error,
            ],
        )?;
        Ok(())
    }

    /// Newest first.
    pub fn recent_requests(&self, limit: usize) -> Result<Vec<RequestLog>> {
        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare_cached("SELECT * FROM requests ORDER BY ts_ms DESC, rowid DESC LIMIT ?1")?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map([limit], row_to_log)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn stats_since(&self, since_ms: i64) -> Result<Stats> {
        let conn = self.conn.lock();
        let mut stats = conn.query_row(
            &format!(
                "SELECT COUNT(*),
                        COALESCE(SUM(CASE WHEN {ERROR_COND} THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(input_tokens), 0),
                        COALESCE(SUM(output_tokens), 0),
                        COALESCE(SUM(cost_usd), 0.0),
                        COALESCE(SUM(squeeze_saved_tokens), 0),
                        COALESCE(SUM(saved_usd), 0.0),
                        COALESCE(AVG(latency_ms), 0.0)
                 FROM requests WHERE ts_ms >= ?1"
            ),
            [since_ms],
            |r| {
                Ok(Stats {
                    requests: to_u64(r.get(0)?),
                    errors: to_u64(r.get(1)?),
                    input_tokens: to_u64(r.get(2)?),
                    output_tokens: to_u64(r.get(3)?),
                    cost_usd: r.get(4)?,
                    saved_tokens: to_u64(r.get(5)?),
                    saved_usd: r.get(6)?,
                    avg_latency_ms: r.get(7)?,
                    by_provider: Vec::new(),
                })
            },
        )?;
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT provider,
                    COUNT(*) AS n,
                    COALESCE(SUM(CASE WHEN {ERROR_COND} THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(input_tokens), 0),
                    COALESCE(SUM(output_tokens), 0),
                    COALESCE(SUM(cost_usd), 0.0)
             FROM requests
             WHERE ts_ms >= ?1 AND provider IS NOT NULL
             GROUP BY provider
             ORDER BY n DESC, provider ASC"
        ))?;
        let rows = stmt.query_map([since_ms], |r| {
            Ok(ProviderStat {
                provider: r.get(0)?,
                requests: to_u64(r.get(1)?),
                errors: to_u64(r.get(2)?),
                input_tokens: to_u64(r.get(3)?),
                output_tokens: to_u64(r.get(4)?),
                cost_usd: r.get(5)?,
            })
        })?;
        stats.by_provider = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(stats)
    }

    /// Last `days` local days (oldest first, today last), zero-filled.
    pub fn daily_series(&self, days: u32) -> Result<Vec<DailyPoint>> {
        if days == 0 {
            return Ok(Vec::new());
        }
        let today = local_today();
        let start = today
            .checked_sub((i64::from(days) - 1).days())
            .unwrap_or(today);
        let start_s = start.to_string();

        let mut by_day = std::collections::HashMap::<String, DailyPoint>::new();
        {
            let conn = self.conn.lock();
            let mut stmt = conn.prepare_cached(
                "SELECT day, COUNT(*),
                        COALESCE(SUM(cost_usd), 0.0),
                        COALESCE(SUM(squeeze_saved_tokens), 0),
                        COALESCE(SUM(saved_usd), 0.0)
                 FROM requests WHERE day >= ?1 GROUP BY day",
            )?;
            let rows = stmt.query_map([&start_s], |r| {
                Ok(DailyPoint {
                    date: r.get(0)?,
                    requests: to_u64(r.get(1)?),
                    cost_usd: r.get(2)?,
                    saved_tokens: to_u64(r.get(3)?),
                    saved_usd: r.get(4)?,
                })
            })?;
            for p in rows {
                let p = p?;
                by_day.insert(p.date.clone(), p);
            }
        }

        let mut out = Vec::with_capacity(days as usize);
        let mut d: Date = start;
        while d <= today {
            let key = d.to_string();
            out.push(by_day.remove(&key).unwrap_or(DailyPoint {
                date: key,
                ..Default::default()
            }));
            match d.tomorrow() {
                Ok(next) => d = next,
                Err(_) => break,
            }
        }
        Ok(out)
    }

    /// (profile, tier, usd) spend for a local day YYYY-MM-DD.
    pub fn spend_by_tier(&self, day: &str) -> Result<Vec<(String, String, f64)>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT profile, tier, COALESCE(SUM(cost_usd), 0.0)
             FROM requests
             WHERE day = ?1 AND profile IS NOT NULL AND tier IS NOT NULL
             GROUP BY profile, tier
             ORDER BY profile, tier",
        )?;
        let rows = stmt.query_map([day], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn prune_older_than(&self, cutoff_ms: i64) -> Result<usize> {
        let conn = self.conn.lock();
        Ok(conn.execute("DELETE FROM requests WHERE ts_ms < ?1", [cutoff_ms])?)
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare_cached("SELECT * FROM accounts ORDER BY provider, created_at_ms, id")?;
        let rows = stmt.query_map([], row_to_account)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_account(&self, id: &str) -> Result<Account> {
        let conn = self.conn.lock();
        conn.query_row("SELECT * FROM accounts WHERE id = ?1", [id], row_to_account)
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("account {id}")))
    }

    pub fn insert_account(&self, acc: &Account) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO accounts (id, provider, label, enabled, base_url, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                acc.id,
                acc.provider,
                acc.label,
                i64::from(acc.enabled),
                acc.base_url,
                acc.created_at_ms
            ],
        )?;
        Ok(())
    }

    pub fn update_account(&self, acc: &Account) -> Result<()> {
        let conn = self.conn.lock();
        let n = conn.execute(
            "UPDATE accounts SET provider = ?2, label = ?3, enabled = ?4, base_url = ?5,
                    created_at_ms = ?6
             WHERE id = ?1",
            params![
                acc.id,
                acc.provider,
                acc.label,
                i64::from(acc.enabled),
                acc.base_url,
                acc.created_at_ms
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("account {}", acc.id)));
        }
        Ok(())
    }

    pub fn delete_account(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let n = conn.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("account {id}")));
        }
        Ok(())
    }
}
