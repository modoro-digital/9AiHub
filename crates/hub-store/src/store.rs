//! SQLite usage ledger and account table.

use crate::{Account, DailyPoint, RequestLog, Result, Stats, Store, StoreError};
use jiff::{civil::Date, tz::TimeZone, Timestamp, ToSpan};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Schema migrations; index `i` brings the schema to `user_version = i + 1`.
/// Never edit an entry once released: append a new one.
pub(crate) const MIGRATIONS: &[&str] = &[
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
    // v2: analytics. An hourly rollup kept in sync by triggers (so range
    // totals, breakdowns and series read a few hundred rows instead of the
    // whole ledger), plus partial indexes over successful requests that let
    // latency percentiles walk an index in latency order.
    // NULL dimension values are stored as '' in the rollup (primary keys
    // treat NULLs as distinct).
    r#"
    CREATE TABLE IF NOT EXISTS usage_hourly (
        hour_ms            INTEGER NOT NULL,
        day                TEXT NOT NULL,
        provider           TEXT NOT NULL,
        model              TEXT NOT NULL,
        client             TEXT NOT NULL,
        profile            TEXT NOT NULL,
        requests           INTEGER NOT NULL DEFAULT 0,
        errors             INTEGER NOT NULL DEFAULT 0,
        fallbacks          INTEGER NOT NULL DEFAULT 0,
        input_tokens       INTEGER NOT NULL DEFAULT 0,
        output_tokens      INTEGER NOT NULL DEFAULT 0,
        cache_read_tokens  INTEGER NOT NULL DEFAULT 0,
        cache_write_tokens INTEGER NOT NULL DEFAULT 0,
        cost_usd           REAL NOT NULL DEFAULT 0,
        saved_tokens       INTEGER NOT NULL DEFAULT 0,
        saved_usd          REAL NOT NULL DEFAULT 0,
        latency_sum        INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (hour_ms, day, provider, model, client, profile)
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS idx_usage_hourly_day ON usage_hourly(day);

    INSERT INTO usage_hourly
    SELECT (ts_ms / 3600000) * 3600000, day,
           COALESCE(provider, ''), COALESCE(model, ''), COALESCE(client, ''), COALESCE(profile, ''),
           COUNT(*),
           SUM(CASE WHEN status >= 400 OR error IS NOT NULL THEN 1 ELSE 0 END),
           SUM(CASE WHEN attempts > 1 THEN 1 ELSE 0 END),
           SUM(input_tokens), SUM(output_tokens), SUM(cache_read_tokens), SUM(cache_write_tokens),
           SUM(cost_usd), SUM(squeeze_saved_tokens), SUM(saved_usd), SUM(latency_ms)
    FROM requests
    GROUP BY 1, 2, 3, 4, 5, 6;

    CREATE TRIGGER IF NOT EXISTS requests_rollup_insert AFTER INSERT ON requests BEGIN
        INSERT INTO usage_hourly VALUES (
            (NEW.ts_ms / 3600000) * 3600000, NEW.day,
            COALESCE(NEW.provider, ''), COALESCE(NEW.model, ''),
            COALESCE(NEW.client, ''), COALESCE(NEW.profile, ''),
            1,
            CASE WHEN NEW.status >= 400 OR NEW.error IS NOT NULL THEN 1 ELSE 0 END,
            CASE WHEN NEW.attempts > 1 THEN 1 ELSE 0 END,
            NEW.input_tokens, NEW.output_tokens, NEW.cache_read_tokens, NEW.cache_write_tokens,
            NEW.cost_usd, NEW.squeeze_saved_tokens, NEW.saved_usd, NEW.latency_ms)
        ON CONFLICT (hour_ms, day, provider, model, client, profile) DO UPDATE SET
            requests = requests + excluded.requests,
            errors = errors + excluded.errors,
            fallbacks = fallbacks + excluded.fallbacks,
            input_tokens = input_tokens + excluded.input_tokens,
            output_tokens = output_tokens + excluded.output_tokens,
            cache_read_tokens = cache_read_tokens + excluded.cache_read_tokens,
            cache_write_tokens = cache_write_tokens + excluded.cache_write_tokens,
            cost_usd = cost_usd + excluded.cost_usd,
            saved_tokens = saved_tokens + excluded.saved_tokens,
            saved_usd = saved_usd + excluded.saved_usd,
            latency_sum = latency_sum + excluded.latency_sum;
    END;

    CREATE TRIGGER IF NOT EXISTS requests_rollup_delete AFTER DELETE ON requests BEGIN
        UPDATE usage_hourly SET
            requests = requests - 1,
            errors = errors - (CASE WHEN OLD.status >= 400 OR OLD.error IS NOT NULL THEN 1 ELSE 0 END),
            fallbacks = fallbacks - (CASE WHEN OLD.attempts > 1 THEN 1 ELSE 0 END),
            input_tokens = input_tokens - OLD.input_tokens,
            output_tokens = output_tokens - OLD.output_tokens,
            cache_read_tokens = cache_read_tokens - OLD.cache_read_tokens,
            cache_write_tokens = cache_write_tokens - OLD.cache_write_tokens,
            cost_usd = cost_usd - OLD.cost_usd,
            saved_tokens = saved_tokens - OLD.squeeze_saved_tokens,
            saved_usd = saved_usd - OLD.saved_usd,
            latency_sum = latency_sum - OLD.latency_ms
        WHERE hour_ms = (OLD.ts_ms / 3600000) * 3600000 AND day = OLD.day
          AND provider = COALESCE(OLD.provider, '') AND model = COALESCE(OLD.model, '')
          AND client = COALESCE(OLD.client, '') AND profile = COALESCE(OLD.profile, '');
        DELETE FROM usage_hourly
        WHERE hour_ms = (OLD.ts_ms / 3600000) * 3600000 AND day = OLD.day
          AND provider = COALESCE(OLD.provider, '') AND model = COALESCE(OLD.model, '')
          AND client = COALESCE(OLD.client, '') AND profile = COALESCE(OLD.profile, '')
          AND requests <= 0;
    END;

    CREATE INDEX IF NOT EXISTS idx_requests_ok_latency
        ON requests(latency_ms, ts_ms) WHERE status < 400 AND error IS NULL;
    CREATE INDEX IF NOT EXISTS idx_requests_ok_provider
        ON requests(provider, latency_ms, ts_ms) WHERE status < 400 AND error IS NULL;
    CREATE INDEX IF NOT EXISTS idx_requests_ok_model
        ON requests(provider, model, latency_ms, ts_ms) WHERE status < 400 AND error IS NULL;
    CREATE INDEX IF NOT EXISTS idx_requests_ok_client
        ON requests(client, latency_ms, ts_ms) WHERE status < 400 AND error IS NULL;
    CREATE INDEX IF NOT EXISTS idx_requests_ok_profile
        ON requests(profile, latency_ms, ts_ms) WHERE status < 400 AND error IS NULL;
    "#,
    // v3: remote access (ADR-008): users, sessions, hub-issued API keys,
    // per-key hourly usage rollup and the audit log. `requests.key_id` links a
    // request to the hub key that made it. The key rollup has an insert trigger
    // only: log retention pruning must not give quota back.
    r#"
    ALTER TABLE requests ADD COLUMN key_id TEXT;
    CREATE INDEX IF NOT EXISTS idx_requests_key ON requests(key_id, ts_ms) WHERE key_id IS NOT NULL;

    CREATE TABLE IF NOT EXISTS users (
        id              TEXT PRIMARY KEY,
        username        TEXT NOT NULL UNIQUE COLLATE NOCASE,
        role            TEXT NOT NULL CHECK (role IN ('owner', 'user')),
        password_hash   TEXT NOT NULL,
        totp_enabled    INTEGER NOT NULL DEFAULT 0,
        totp_last_step  INTEGER NOT NULL DEFAULT 0,
        disabled        INTEGER NOT NULL DEFAULT 0,
        failed_logins   INTEGER NOT NULL DEFAULT 0,
        locked_until_ms INTEGER NOT NULL DEFAULT 0,
        created_at_ms   INTEGER NOT NULL,
        last_login_ms   INTEGER
    );
    CREATE UNIQUE INDEX IF NOT EXISTS idx_users_one_owner ON users(role) WHERE role = 'owner';

    CREATE TABLE IF NOT EXISTS sessions (
        id_hash       TEXT PRIMARY KEY,
        user_id       TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        csrf          TEXT NOT NULL,
        created_at_ms INTEGER NOT NULL,
        expires_at_ms INTEGER NOT NULL,
        last_seen_ms  INTEGER NOT NULL,
        ip            TEXT,
        user_agent    TEXT
    );
    CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);

    CREATE TABLE IF NOT EXISTS api_keys (
        id             TEXT PRIMARY KEY,
        name           TEXT NOT NULL,
        user_id        TEXT REFERENCES users(id) ON DELETE CASCADE,
        hash           TEXT NOT NULL UNIQUE,
        prefix         TEXT NOT NULL,
        daily_tokens   INTEGER,
        monthly_tokens INTEGER,
        daily_usd      REAL,
        monthly_usd    REAL,
        rpm            INTEGER,
        models         TEXT NOT NULL DEFAULT '[]',
        expires_at_ms  INTEGER,
        revoked_at_ms  INTEGER,
        created_at_ms  INTEGER NOT NULL,
        last_used_ms   INTEGER
    );
    CREATE INDEX IF NOT EXISTS idx_api_keys_user ON api_keys(user_id);

    CREATE TABLE IF NOT EXISTS key_usage_hourly (
        key_id        TEXT NOT NULL,
        hour_ms       INTEGER NOT NULL,
        day           TEXT NOT NULL,
        requests      INTEGER NOT NULL DEFAULT 0,
        errors        INTEGER NOT NULL DEFAULT 0,
        input_tokens  INTEGER NOT NULL DEFAULT 0,
        output_tokens INTEGER NOT NULL DEFAULT 0,
        cost_usd      REAL NOT NULL DEFAULT 0,
        PRIMARY KEY (key_id, hour_ms)
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS idx_key_usage_day ON key_usage_hourly(key_id, day);

    CREATE TRIGGER IF NOT EXISTS requests_key_rollup_insert AFTER INSERT ON requests
    WHEN NEW.key_id IS NOT NULL BEGIN
        INSERT INTO key_usage_hourly VALUES (
            NEW.key_id, (NEW.ts_ms / 3600000) * 3600000, NEW.day, 1,
            CASE WHEN NEW.status >= 400 OR NEW.error IS NOT NULL THEN 1 ELSE 0 END,
            NEW.input_tokens, NEW.output_tokens, NEW.cost_usd)
        ON CONFLICT (key_id, hour_ms) DO UPDATE SET
            requests = requests + 1,
            errors = errors + excluded.errors,
            input_tokens = input_tokens + excluded.input_tokens,
            output_tokens = output_tokens + excluded.output_tokens,
            cost_usd = cost_usd + excluded.cost_usd;
    END;

    CREATE TABLE IF NOT EXISTS audit_log (
        id     INTEGER PRIMARY KEY AUTOINCREMENT,
        ts_ms  INTEGER NOT NULL,
        actor  TEXT NOT NULL,
        ip     TEXT,
        action TEXT NOT NULL,
        target TEXT,
        detail TEXT,
        ok     INTEGER NOT NULL DEFAULT 1
    );
    CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_log(ts_ms);
    "#,
    // v4: how a request was paid for (`subscription` for CLI-bridge requests, ADR-009).
    // Keep this migration a single ALTER: `migrate` skips it when the column already
    // exists (databases from pre-release CLI-bridge builds had it as v3).
    r#"
    ALTER TABLE requests ADD COLUMN billing TEXT;
    "#,
    // v5: Runaway Guard per-key session caps (ADR-015).
    r#"
    ALTER TABLE api_keys ADD COLUMN session_tokens INTEGER;
    ALTER TABLE api_keys ADD COLUMN session_usd REAL;
    "#,
    // v6: Prove (ADR-016): saved task set, runs and graded attempts. Metadata only.
    r#"
    CREATE TABLE IF NOT EXISTS prove_tasks (
        id             TEXT PRIMARY KEY,
        repo           TEXT NOT NULL,
        commit_sha     TEXT NOT NULL,
        parent_sha     TEXT NOT NULL,
        files          INTEGER NOT NULL DEFAULT 0,
        lines          INTEGER NOT NULL DEFAULT 0,
        touched_bytes  INTEGER NOT NULL DEFAULT 0,
        test_files     TEXT NOT NULL DEFAULT '[]',
        test_cmd       TEXT NOT NULL,
        prepare_cmd    TEXT,
        verified_at_ms INTEGER NOT NULL,
        dropped        INTEGER NOT NULL DEFAULT 0,
        UNIQUE (repo, commit_sha)
    );

    CREATE TABLE IF NOT EXISTS prove_runs (
        id             TEXT PRIMARY KEY,
        repo           TEXT NOT NULL,
        created_at_ms  INTEGER NOT NULL,
        finished_at_ms INTEGER,
        models         TEXT NOT NULL DEFAULT '[]',
        tasks          INTEGER NOT NULL DEFAULT 0,
        budget_usd     REAL NOT NULL DEFAULT 0,
        attempt_usd    REAL NOT NULL DEFAULT 0,
        key_id         TEXT,
        harness        TEXT NOT NULL,
        sandbox        TEXT NOT NULL,
        status         TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_prove_runs_created ON prove_runs(created_at_ms);

    CREATE TABLE IF NOT EXISTS prove_attempts (
        id             TEXT PRIMARY KEY,
        run_id         TEXT NOT NULL REFERENCES prove_runs(id) ON DELETE CASCADE,
        task_id        TEXT NOT NULL REFERENCES prove_tasks(id) ON DELETE CASCADE,
        model          TEXT NOT NULL,
        outcome        TEXT NOT NULL,
        input_tokens   INTEGER NOT NULL DEFAULT 0,
        output_tokens  INTEGER NOT NULL DEFAULT 0,
        cost_usd       REAL NOT NULL DEFAULT 0,
        duration_ms    INTEGER NOT NULL DEFAULT 0,
        turns          INTEGER NOT NULL DEFAULT 0,
        requests       INTEGER NOT NULL DEFAULT 0,
        invalid_reason TEXT,
        created_at_ms  INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_prove_attempts_run ON prove_attempts(run_id);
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
    // Pre-release CLI-bridge builds (ADR-009) used v3 for the `billing` column alone,
    // before remote access (ADR-008) took v3. Such a database has `billing` but no
    // `users` table: run the ADR-008 migration for it, then skip the `billing` ALTER.
    let mut current = current;
    if current == 3 && !table_exists(conn, "users")? {
        current = 2;
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current.max(0) as usize) {
        let tx = conn.transaction()?;
        let skip = i + 1 == BILLING_MIGRATION && column_exists(&tx, "requests", "billing")?;
        if !skip {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

/// Schema version whose migration adds `requests.billing`.
const BILLING_MIGRATION: usize = 4;

fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
        [table, column],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

pub(crate) fn to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

pub(crate) fn row_to_log(r: &Row<'_>) -> rusqlite::Result<RequestLog> {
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
        billing: r.get("billing")?,
        key_id: r.get("key_id")?,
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

fn insert_log(conn: &Connection, log: &RequestLog) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO requests (
            id, ts_ms, day, client_format, client, requested_model, provider, model,
            account_id, profile, tier, status, stream, latency_ms, ttft_ms,
            input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
            cost_usd, squeeze_saved_tokens, saved_usd, attempts, route_reason, error, key_id,
            billing
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                  ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27)",
    )?
    .execute(params![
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
        log.key_id,
        log.billing,
    ])?;
    Ok(())
}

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
        // `INSERT OR REPLACE` must fire the rollup's delete trigger for the
        // replaced row, or usage_hourly would count it twice.
        conn.pragma_update(None, "recursive_triggers", "ON")?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn insert_request(&self, log: &RequestLog) -> Result<()> {
        let conn = self.conn.lock();
        insert_log(&conn, log)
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

    /// Totals for requests at or after `since_ms` (see [`Store::summary_since`]).
    pub fn stats_since(&self, since_ms: i64) -> Result<Stats> {
        Ok(self.summary_since(since_ms)?.0)
    }

    /// Insert many logs in one transaction (imports, benchmarks).
    pub fn insert_requests(&self, logs: &[RequestLog]) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for log in logs {
            insert_log(&tx, log)?;
        }
        tx.commit()?;
        Ok(())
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
                "SELECT day, SUM(requests),
                        COALESCE(SUM(cost_usd), 0.0),
                        COALESCE(SUM(saved_tokens), 0),
                        COALESCE(SUM(saved_usd), 0.0)
                 FROM usage_hourly WHERE day >= ?1 GROUP BY day",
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
