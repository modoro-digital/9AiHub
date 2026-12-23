//! Remote access (ADR-008): users, sessions, hub-issued API keys, per-key
//! usage and the audit log. Secrets are never stored in clear: passwords as
//! argon2id PHC strings, session tokens and API keys as SHA-256 hex. None of
//! the public structs here carries a hash; hashes are only passed in or
//! compared inside SQL.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::store::to_u64;
use crate::{Result, Store, StoreError};

/// Consecutive failed logins before the account is locked.
pub const LOCKOUT_AFTER: u32 = 5;
/// First lockout duration; doubles with every further failure.
pub const LOCKOUT_BASE_MS: i64 = 30_000;
/// Longest lockout.
pub const LOCKOUT_MAX_MS: i64 = 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserRole {
    Owner,
    User,
}

impl UserRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::User => "user",
        }
    }
    fn parse(s: &str) -> Self {
        if s == "owner" {
            Self::Owner
        } else {
            Self::User
        }
    }
}

/// A dashboard account (no credentials).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    pub role: UserRole,
    pub disabled: bool,
    pub totp_enabled: bool,
    pub created_at_ms: i64,
    pub last_login_ms: Option<i64>,
    /// Lockout end (unix ms; 0 = not locked).
    pub locked_until_ms: i64,
    #[serde(skip)]
    pub failed_logins: u32,
    #[serde(skip)]
    pub totp_last_step: i64,
}

/// Session row (the token itself is never stored).
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub user_id: String,
    pub csrf: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub last_seen_ms: i64,
}

/// Optional limits of a hub-issued key. `None` = unlimited.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct KeyLimits {
    /// Input + output tokens per local day.
    pub daily_tokens: Option<u64>,
    /// Input + output tokens per local calendar month.
    pub monthly_tokens: Option<u64>,
    pub daily_usd: Option<f64>,
    pub monthly_usd: Option<f64>,
    /// Requests per minute.
    pub rpm: Option<u32>,
    /// Allowed model/profile globs (`*` wildcard); empty = any model.
    pub models: Vec<String>,
    /// Runaway Guard (ADR-015): tokens per agent session, replacing `[guard] session_tokens`.
    pub session_tokens: Option<u64>,
    /// Runaway Guard (ADR-015): USD per agent session, replacing `[guard] session_usd`.
    pub session_usd: Option<f64>,
}

/// A hub-issued `/v1` key (`sk-hub-u-…`) without its hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiKey {
    pub id: String,
    pub name: String,
    /// Owning user; `None` = standalone key.
    pub user_id: Option<String>,
    /// Display prefix (`sk-hub-u-abcd`), never enough to use the key.
    pub prefix: String,
    #[serde(flatten)]
    pub limits: KeyLimits,
    pub expires_at_ms: Option<i64>,
    pub revoked_at_ms: Option<i64>,
    pub created_at_ms: i64,
    pub last_used_ms: Option<i64>,
}

/// Usage totals of a key over some window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct KeyUsage {
    pub requests: u64,
    pub errors: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
}

impl KeyUsage {
    pub fn tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

/// One audit log entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AuditEntry {
    #[serde(default)]
    pub id: i64,
    pub ts_ms: i64,
    /// `owner:<name>`, `user:<name>`, `admin-token`, `cli`, `anonymous`, …
    pub actor: String,
    pub ip: Option<String>,
    /// `login`, `login.failed`, `key.create`, `public.on`, …
    pub action: String,
    pub target: Option<String>,
    pub detail: Option<String>,
    pub ok: bool,
}

/// Outcome of [`Store::record_login_failure`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginFailure {
    pub failed_logins: u32,
    /// 0 when not (yet) locked.
    pub locked_until_ms: i64,
}

/// Lockout duration after `failed` consecutive failures (0 below the threshold).
pub fn lockout_ms(failed: u32) -> i64 {
    if failed < LOCKOUT_AFTER {
        return 0;
    }
    let exp = (failed - LOCKOUT_AFTER).min(20);
    LOCKOUT_BASE_MS
        .saturating_mul(1i64 << exp)
        .min(LOCKOUT_MAX_MS)
}

fn row_to_user(r: &Row<'_>) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get("id")?,
        username: r.get("username")?,
        role: UserRole::parse(&r.get::<_, String>("role")?),
        disabled: r.get::<_, i64>("disabled")? != 0,
        totp_enabled: r.get::<_, i64>("totp_enabled")? != 0,
        created_at_ms: r.get("created_at_ms")?,
        last_login_ms: r.get("last_login_ms")?,
        locked_until_ms: r.get("locked_until_ms")?,
        failed_logins: u32::try_from(r.get::<_, i64>("failed_logins")?).unwrap_or(0),
        totp_last_step: r.get("totp_last_step")?,
    })
}

fn opt_u64(v: Option<i64>) -> Option<u64> {
    v.map(to_u64)
}

fn row_to_key(r: &Row<'_>) -> rusqlite::Result<ApiKey> {
    let models: String = r.get("models")?;
    Ok(ApiKey {
        id: r.get("id")?,
        name: r.get("name")?,
        user_id: r.get("user_id")?,
        prefix: r.get("prefix")?,
        limits: KeyLimits {
            daily_tokens: opt_u64(r.get("daily_tokens")?),
            monthly_tokens: opt_u64(r.get("monthly_tokens")?),
            daily_usd: r.get("daily_usd")?,
            monthly_usd: r.get("monthly_usd")?,
            rpm: r
                .get::<_, Option<i64>>("rpm")?
                .map(|v| u32::try_from(v).unwrap_or(u32::MAX)),
            models: serde_json::from_str(&models).unwrap_or_default(),
            session_tokens: opt_u64(r.get("session_tokens")?),
            session_usd: r.get("session_usd")?,
        },
        expires_at_ms: r.get("expires_at_ms")?,
        revoked_at_ms: r.get("revoked_at_ms")?,
        created_at_ms: r.get("created_at_ms")?,
        last_used_ms: r.get("last_used_ms")?,
    })
}

fn row_to_usage(r: &Row<'_>, off: usize) -> rusqlite::Result<KeyUsage> {
    Ok(KeyUsage {
        requests: to_u64(r.get::<_, Option<i64>>(off)?.unwrap_or(0)),
        errors: to_u64(r.get::<_, Option<i64>>(off + 1)?.unwrap_or(0)),
        input_tokens: to_u64(r.get::<_, Option<i64>>(off + 2)?.unwrap_or(0)),
        output_tokens: to_u64(r.get::<_, Option<i64>>(off + 3)?.unwrap_or(0)),
        cost_usd: r.get::<_, Option<f64>>(off + 4)?.unwrap_or(0.0),
    })
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

const USAGE_COLS: &str =
    "SUM(requests), SUM(errors), SUM(input_tokens), SUM(output_tokens), SUM(cost_usd)";

impl Store {
    // ------------------------------------------------------------- users

    pub fn create_user(
        &self,
        id: &str,
        username: &str,
        role: UserRole,
        password_hash: &str,
        now_ms: i64,
    ) -> Result<User> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO users (id, username, role, password_hash, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, username, role.as_str(), password_hash, now_ms],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(f, _)
                if f.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                if role == UserRole::Owner {
                    StoreError::Config(format!(
                        "user '{username}' already exists, or an owner already exists"
                    ))
                } else {
                    StoreError::Config(format!("user '{username}' already exists"))
                }
            }
            other => other.into(),
        })?;
        conn.query_row("SELECT * FROM users WHERE id = ?1", [id], row_to_user)
            .map_err(Into::into)
    }

    pub fn list_users(&self) -> Result<Vec<User>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM users ORDER BY role = 'owner' DESC, created_at_ms, username",
        )?;
        let rows = stmt.query_map([], row_to_user)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_user(&self, id: &str) -> Result<User> {
        let conn = self.conn.lock();
        conn.query_row("SELECT * FROM users WHERE id = ?1", [id], row_to_user)
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("user {id}")))
    }

    /// User by id or (case-insensitive) username.
    pub fn find_user(&self, id_or_name: &str) -> Result<User> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT * FROM users WHERE id = ?1 OR username = ?1 COLLATE NOCASE
             ORDER BY id = ?1 DESC LIMIT 1",
            [id_or_name],
            row_to_user,
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("user {id_or_name}")))
    }

    /// The owner account, if one was created.
    pub fn owner(&self) -> Result<Option<User>> {
        let conn = self.conn.lock();
        Ok(conn
            .query_row(
                "SELECT * FROM users WHERE role = 'owner' LIMIT 1",
                [],
                row_to_user,
            )
            .optional()?)
    }

    /// `(user, password hash)` for a login attempt.
    pub fn user_credentials(&self, username: &str) -> Result<Option<(User, String)>> {
        let conn = self.conn.lock();
        Ok(conn
            .query_row(
                "SELECT * FROM users WHERE username = ?1 COLLATE NOCASE",
                [username],
                |r| Ok((row_to_user(r)?, r.get::<_, String>("password_hash")?)),
            )
            .optional()?)
    }

    /// Password hash of a user (for re-authentication).
    pub fn password_hash(&self, id: &str) -> Result<String> {
        let conn = self.conn.lock();
        conn.query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("user {id}")))
    }

    /// Replace the password, clear the lockout and end every session.
    pub fn set_password(&self, id: &str, password_hash: &str) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let n = tx.execute(
            "UPDATE users SET password_hash = ?2, failed_logins = 0, locked_until_ms = 0
             WHERE id = ?1",
            params![id, password_hash],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("user {id}")));
        }
        tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Enable/disable a user. Disabling ends every session.
    pub fn set_user_disabled(&self, id: &str, disabled: bool) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let n = tx.execute(
            "UPDATE users SET disabled = ?2 WHERE id = ?1",
            params![id, i64::from(disabled)],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("user {id}")));
        }
        if disabled {
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Delete a user with their sessions and keys (cascade).
    pub fn delete_user(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let n = conn.execute("DELETE FROM users WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("user {id}")));
        }
        Ok(())
    }

    /// Count a failed login and apply the lockout backoff.
    pub fn record_login_failure(&self, id: &str, now_ms: i64) -> Result<LoginFailure> {
        let conn = self.conn.lock();
        let failed: i64 = conn.query_row(
            "UPDATE users SET failed_logins = failed_logins + 1 WHERE id = ?1
             RETURNING failed_logins",
            [id],
            |r| r.get(0),
        )?;
        let failed = u32::try_from(failed).unwrap_or(u32::MAX);
        let lock = lockout_ms(failed);
        let until = if lock > 0 { now_ms + lock } else { 0 };
        if until > 0 {
            conn.execute(
                "UPDATE users SET locked_until_ms = ?2 WHERE id = ?1",
                params![id, until],
            )?;
        }
        Ok(LoginFailure {
            failed_logins: failed,
            locked_until_ms: until,
        })
    }

    pub fn record_login_success(&self, id: &str, now_ms: i64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE users SET failed_logins = 0, locked_until_ms = 0, last_login_ms = ?2
             WHERE id = ?1",
            params![id, now_ms],
        )?;
        Ok(())
    }

    /// Clear a lockout without changing the password.
    pub fn unlock_user(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE users SET failed_logins = 0, locked_until_ms = 0 WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    pub fn set_totp_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let conn = self.conn.lock();
        let n = conn.execute(
            "UPDATE users SET totp_enabled = ?2, totp_last_step = 0 WHERE id = ?1",
            params![id, i64::from(enabled)],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("user {id}")));
        }
        Ok(())
    }

    /// Accept TOTP time step `step` once: `false` if it (or a later one) was
    /// already used (replay).
    pub fn consume_totp_step(&self, id: &str, step: i64) -> Result<bool> {
        let conn = self.conn.lock();
        let n = conn.execute(
            "UPDATE users SET totp_last_step = ?2 WHERE id = ?1 AND totp_last_step < ?2",
            params![id, step],
        )?;
        Ok(n == 1)
    }

    // ---------------------------------------------------------- sessions

    pub fn create_session(
        &self,
        id_hash: &str,
        s: &Session,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO sessions (id_hash, user_id, csrf, created_at_ms, expires_at_ms,
                                   last_seen_ms, ip, user_agent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id_hash,
                s.user_id,
                s.csrf,
                s.created_at_ms,
                s.expires_at_ms,
                s.last_seen_ms,
                ip,
                user_agent
            ],
        )?;
        Ok(())
    }

    /// Session + user for a token hash (expiry is checked by the caller).
    pub fn session(&self, id_hash: &str) -> Result<Option<(Session, User)>> {
        let conn = self.conn.lock();
        Ok(conn
            .query_row(
                "SELECT s.user_id AS s_user, s.csrf, s.created_at_ms AS s_created,
                        s.expires_at_ms, s.last_seen_ms, u.*
                 FROM sessions s JOIN users u ON u.id = s.user_id
                 WHERE s.id_hash = ?1",
                [id_hash],
                |r| {
                    Ok((
                        Session {
                            user_id: r.get("s_user")?,
                            csrf: r.get("csrf")?,
                            created_at_ms: r.get("s_created")?,
                            expires_at_ms: r.get("expires_at_ms")?,
                            last_seen_ms: r.get("last_seen_ms")?,
                        },
                        row_to_user(r)?,
                    ))
                },
            )
            .optional()?)
    }

    pub fn touch_session(&self, id_hash: &str, now_ms: i64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE sessions SET last_seen_ms = ?2 WHERE id_hash = ?1",
            params![id_hash, now_ms],
        )?;
        Ok(())
    }

    pub fn delete_session(&self, id_hash: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM sessions WHERE id_hash = ?1", [id_hash])?;
        Ok(())
    }

    pub fn delete_user_sessions(&self, user_id: &str) -> Result<usize> {
        let conn = self.conn.lock();
        Ok(conn.execute("DELETE FROM sessions WHERE user_id = ?1", [user_id])?)
    }

    /// Remove sessions past their absolute expiry or idle for `idle_ms`.
    pub fn prune_sessions(&self, now_ms: i64, idle_ms: i64) -> Result<usize> {
        let conn = self.conn.lock();
        Ok(conn.execute(
            "DELETE FROM sessions WHERE expires_at_ms <= ?1 OR last_seen_ms <= ?2",
            params![now_ms, now_ms - idle_ms],
        )?)
    }

    pub fn session_count(&self, user_id: &str) -> Result<u64> {
        let conn = self.conn.lock();
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE user_id = ?1",
            [user_id],
            |r| r.get(0),
        )?;
        Ok(to_u64(n))
    }

    // -------------------------------------------------------------- keys

    pub fn insert_key(&self, key: &ApiKey, hash: &str) -> Result<()> {
        let conn = self.conn.lock();
        let l = &key.limits;
        conn.execute(
            "INSERT INTO api_keys (id, name, user_id, hash, prefix, daily_tokens, monthly_tokens,
                                   daily_usd, monthly_usd, rpm, models, expires_at_ms,
                                   revoked_at_ms, created_at_ms, last_used_ms,
                                   session_tokens, session_usd)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                key.id,
                key.name,
                key.user_id,
                hash,
                key.prefix,
                l.daily_tokens.map(to_i64),
                l.monthly_tokens.map(to_i64),
                l.daily_usd,
                l.monthly_usd,
                l.rpm.map(i64::from),
                serde_json::to_string(&l.models).unwrap_or_else(|_| "[]".into()),
                key.expires_at_ms,
                key.revoked_at_ms,
                key.created_at_ms,
                key.last_used_ms,
                l.session_tokens.map(to_i64),
                l.session_usd,
            ],
        )?;
        Ok(())
    }

    /// Keys, newest first; only `user_id`'s when given.
    pub fn list_keys(&self, user_id: Option<&str>) -> Result<Vec<ApiKey>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM api_keys WHERE ?1 IS NULL OR user_id = ?1
             ORDER BY created_at_ms DESC, id",
        )?;
        let rows = stmt.query_map([user_id], row_to_key)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_key(&self, id: &str) -> Result<ApiKey> {
        let conn = self.conn.lock();
        conn.query_row("SELECT * FROM api_keys WHERE id = ?1", [id], row_to_key)
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("key {id}")))
    }

    /// Key by SHA-256 hex of the presented token (revoked keys included, so
    /// callers can say "revoked" instead of "invalid").
    pub fn key_by_hash(&self, hash: &str) -> Result<Option<ApiKey>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("SELECT * FROM api_keys WHERE hash = ?1")?;
        let key = stmt.query_row([hash], row_to_key).optional()?;
        Ok(key)
    }

    pub fn update_key(
        &self,
        id: &str,
        name: &str,
        limits: &KeyLimits,
        expires_at_ms: Option<i64>,
    ) -> Result<()> {
        let conn = self.conn.lock();
        let n = conn.execute(
            "UPDATE api_keys SET name = ?2, daily_tokens = ?3, monthly_tokens = ?4,
                    daily_usd = ?5, monthly_usd = ?6, rpm = ?7, models = ?8, expires_at_ms = ?9,
                    session_tokens = ?10, session_usd = ?11
             WHERE id = ?1",
            params![
                id,
                name,
                limits.daily_tokens.map(to_i64),
                limits.monthly_tokens.map(to_i64),
                limits.daily_usd,
                limits.monthly_usd,
                limits.rpm.map(i64::from),
                serde_json::to_string(&limits.models).unwrap_or_else(|_| "[]".into()),
                expires_at_ms,
                limits.session_tokens.map(to_i64),
                limits.session_usd,
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("key {id}")));
        }
        Ok(())
    }

    /// Revoke a key (idempotent; the first revocation time is kept).
    pub fn revoke_key(&self, id: &str, now_ms: i64) -> Result<()> {
        let conn = self.conn.lock();
        let n = conn.execute(
            "UPDATE api_keys SET revoked_at_ms = COALESCE(revoked_at_ms, ?2) WHERE id = ?1",
            params![id, now_ms],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("key {id}")));
        }
        Ok(())
    }

    pub fn touch_key(&self, id: &str, now_ms: i64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE api_keys SET last_used_ms = ?2 WHERE id = ?1",
            params![id, now_ms],
        )?;
        Ok(())
    }

    // --------------------------------------------------------- key usage

    /// Per-key usage on local days `>= from_day` (YYYY-MM-DD).
    pub fn key_usage_since_day(&self, from_day: &str) -> Result<HashMap<String, KeyUsage>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT key_id, {USAGE_COLS} FROM key_usage_hourly WHERE day >= ?1 GROUP BY key_id"
        ))?;
        let rows = stmt.query_map([from_day], |r| Ok((r.get(0)?, row_to_usage(r, 1)?)))?;
        Ok(rows.collect::<rusqlite::Result<HashMap<_, _>>>()?)
    }

    /// Per-key usage in hours starting at or after `since_ms`.
    pub fn key_usage_since(&self, since_ms: i64) -> Result<HashMap<String, KeyUsage>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT key_id, {USAGE_COLS} FROM key_usage_hourly WHERE hour_ms >= ?1 GROUP BY key_id"
        ))?;
        let since = since_ms.div_euclid(3_600_000) * 3_600_000;
        let rows = stmt.query_map([since], |r| Ok((r.get(0)?, row_to_usage(r, 1)?)))?;
        Ok(rows.collect::<rusqlite::Result<HashMap<_, _>>>()?)
    }

    /// Daily usage of `key_ids` (summed) on days `>= from_day`, oldest first.
    pub fn key_daily_series(
        &self,
        key_ids: &[String],
        from_day: &str,
    ) -> Result<Vec<(String, KeyUsage)>> {
        if key_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock();
        let ids = serde_json::to_string(key_ids).unwrap_or_else(|_| "[]".into());
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT day, {USAGE_COLS} FROM key_usage_hourly
             WHERE day >= ?1 AND key_id IN (SELECT value FROM json_each(?2))
             GROUP BY day ORDER BY day"
        ))?;
        let rows = stmt.query_map(params![from_day, ids], |r| {
            Ok((r.get(0)?, row_to_usage(r, 1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Newest request logs made with any of `key_ids`.
    pub fn recent_requests_for_keys(
        &self,
        key_ids: &[String],
        limit: usize,
    ) -> Result<Vec<crate::RequestLog>> {
        if key_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock();
        let ids = serde_json::to_string(key_ids).unwrap_or_else(|_| "[]".into());
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM requests WHERE key_id IN (SELECT value FROM json_each(?1))
             ORDER BY ts_ms DESC, rowid DESC LIMIT ?2",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![ids, limit], crate::store::row_to_log)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Drop key rollup rows older than `cutoff_ms` (kept far longer than logs).
    pub fn prune_key_usage(&self, cutoff_ms: i64) -> Result<usize> {
        let conn = self.conn.lock();
        Ok(conn.execute(
            "DELETE FROM key_usage_hourly WHERE hour_ms < ?1",
            [cutoff_ms],
        )?)
    }

    // ------------------------------------------------------------- audit

    pub fn insert_audit(&self, e: &AuditEntry) -> Result<i64> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO audit_log (ts_ms, actor, ip, action, target, detail, ok)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                e.ts_ms,
                e.actor,
                e.ip,
                e.action,
                e.target,
                e.detail,
                i64::from(e.ok)
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Newest first; entries with `id < before` when given.
    pub fn list_audit(&self, limit: usize, before: Option<i64>) -> Result<Vec<AuditEntry>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "SELECT id, ts_ms, actor, ip, action, target, detail, ok FROM audit_log
             WHERE ?1 IS NULL OR id < ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![before, limit], |r| {
            Ok(AuditEntry {
                id: r.get(0)?,
                ts_ms: r.get(1)?,
                actor: r.get(2)?,
                ip: r.get(3)?,
                action: r.get(4)?,
                target: r.get(5)?,
                detail: r.get(6)?,
                ok: r.get::<_, i64>(7)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn prune_audit(&self, cutoff_ms: i64) -> Result<usize> {
        let conn = self.conn.lock();
        Ok(conn.execute("DELETE FROM audit_log WHERE ts_ms < ?1", [cutoff_ms])?)
    }
}
