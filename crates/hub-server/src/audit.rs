//! Audit log of security-relevant actions (ADR-008): logins, user and key
//! changes, configuration changes and public access on/off.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

use crate::admin::store_err;
use crate::state::AppState;
use crate::util::{api_error, now_ms};

/// An entry to write (timestamp added on write).
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub actor: String,
    pub ip: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub detail: Option<String>,
    pub ok: bool,
}

impl AppState {
    /// Write an audit entry (never fails the caller; errors are logged).
    pub fn audit(&self, e: Entry) {
        let row = hub_store::AuditEntry {
            id: 0,
            ts_ms: now_ms(),
            actor: crate::util::truncate(&e.actor, 120),
            ip: e.ip,
            action: e.action,
            target: e.target.map(|t| crate::util::truncate(&t, 200)),
            detail: e
                .detail
                .map(|d| crate::util::truncate(&crate::util::redact(&d), 300)),
            ok: e.ok,
        };
        if let Err(err) = self.store.insert_audit(&row) {
            tracing::warn!(error = %err, "cannot write audit log");
        }
    }
}

/// Action name and target for a state-changing admin API call.
pub fn action_for(method: &Method, path: &str) -> (String, Option<String>) {
    let parts: Vec<&str> = path
        .trim_start_matches("/api/")
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let m = method.as_str();
    let target = parts.get(1).map(|s| (*s).to_string());
    let name = match (m, parts.as_slice()) {
        ("POST", ["keys"]) => "key.create",
        ("PATCH", ["keys", _]) => "key.update",
        ("DELETE", ["keys", _]) => "key.revoke",
        ("POST", ["users"]) => "user.create",
        ("PATCH", ["users", _]) => "user.update",
        ("DELETE", ["users", _]) => "user.delete",
        ("POST", ["users", _, "totp", ..]) => "user.totp",
        ("POST", ["public", "setup"]) => "public.setup",
        ("POST", ["public", "quick"]) => "public.on",
        ("POST", ["public", "start"]) => "public.on",
        ("POST", ["public", "stop"]) => "public.off",
        ("PATCH", ["public"]) => "public.update",
        ("POST", ["public", "token"]) => "public.token.set",
        ("DELETE", ["public", "token"]) => "public.token.remove",
        ("POST", ["guard", _, "resume"]) => "guard.resume",
        ("POST", ["me", "password"]) => "me.password",
        ("POST", ["me", "totp", ..]) => "me.totp",
        ("PUT", ["settings"]) => "config.settings",
        ("PUT", ["profiles"]) => "config.profiles",
        (_, ["providers", ..]) | (_, ["accounts", ..]) | (_, ["custom-providers", ..]) => {
            "config.providers"
        }
        (_, ["clients", ..]) => "config.clients",
        (_, ["share", ..]) => "config.share",
        _ => "",
    };
    let action = if name.is_empty() {
        format!("api {m} {path}")
    } else {
        name.to_string()
    };
    let target = match parts.first() {
        Some(&"public") | Some(&"settings") | Some(&"profiles") | Some(&"me") => None,
        _ => target,
    };
    (action, target)
}

#[derive(Deserialize, Default)]
pub struct AuditQuery {
    limit: Option<usize>,
    before: Option<i64>,
}

/// `GET /api/audit?limit=&before=` (owner only).
pub async fn list(State(st): State<Arc<AppState>>, Query(q): Query<AuditQuery>) -> Response {
    let limit = q.limit.unwrap_or(200).clamp(1, 1000);
    let store = st.store.clone();
    match tokio::task::spawn_blocking(move || store.list_audit(limit, q.before)).await {
        Ok(Ok(rows)) => Json(rows).into_response(),
        Ok(Err(e)) => store_err(e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions() {
        assert_eq!(
            action_for(&Method::POST, "/api/keys"),
            ("key.create".into(), None)
        );
        assert_eq!(
            action_for(&Method::DELETE, "/api/keys/key_1"),
            ("key.revoke".into(), Some("key_1".into()))
        );
        assert_eq!(
            action_for(&Method::POST, "/api/public/stop").0,
            "public.off"
        );
        assert_eq!(
            action_for(&Method::PUT, "/api/settings").0,
            "config.settings"
        );
        assert_eq!(
            action_for(&Method::PATCH, "/api/accounts/acc_1").0,
            "config.providers"
        );
        assert_eq!(action_for(&Method::POST, "/api/zzz").0, "api POST /api/zzz");
    }
}
