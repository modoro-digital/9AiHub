//! Dashboard accounts (ADR-008): login with optional TOTP, sessions, the
//! owner's `/api/users` endpoints and the user's own `/api/me` endpoints.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use hub_store::{Session, Store, User, UserRole};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;

use crate::admin::store_err;
use crate::audit::Entry;
use crate::auth::{
    csrf_ok, resolve_session, Origin, Principal, PLAIN_COOKIE, SECURE_COOKIE, SESSION_TTL_MS,
};
use crate::crypto::{self, sha256_hex};
use crate::state::AppState;
use crate::util::{api_error, now_ms};

type St = State<Arc<AppState>>;

/// Login attempts per client IP: burst.
pub const LOGIN_BURST: f64 = 10.0;
/// Login attempts per client IP: refill per second (one every 6 s).
pub const LOGIN_PER_SEC: f64 = 1.0 / 6.0;
/// TOTP challenge lifetime.
const CHALLENGE_TTL: Duration = Duration::from_secs(300);
/// Wrong codes allowed per challenge.
const CHALLENGE_TRIES: u32 = 5;
/// Pending TOTP enrolment lifetime.
const ENROL_TTL: Duration = Duration::from_secs(600);

/// Secret-store id of a user's TOTP seed.
pub fn totp_secret_id(user_id: &str) -> String {
    format!("totp-{user_id}")
}

struct Challenge {
    user_id: String,
    expires: Instant,
    tries: u32,
}

/// In-memory login state: pending TOTP challenges and enrolments.
#[derive(Default)]
pub struct LoginState {
    challenges: Mutex<HashMap<String, Challenge>>,
    enrol: Mutex<HashMap<String, (String, Instant)>>,
}

/// Validate a username: 2-32 of `[A-Za-z0-9._-]`.
pub fn check_username(u: &str) -> Result<(), String> {
    let ok = (2..=32).contains(&u.chars().count())
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(())
    } else {
        Err("username must be 2-32 letters, digits, '.', '_' or '-'".into())
    }
}

/// Create a user (validates, hashes with argon2id). Blocking: call from
/// `spawn_blocking` or the CLI.
pub fn create_user(
    store: &Store,
    username: &str,
    password: &str,
    role: UserRole,
) -> Result<User, String> {
    let username = username.trim();
    check_username(username)?;
    crypto::check_password(password)?;
    let hash = crypto::hash_password(password).map_err(|e| e.to_string())?;
    let id = format!("usr_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    store
        .create_user(&id, username, role, &hash, now_ms())
        .map_err(|e| e.to_string())
}

/// Set a new password (ends all sessions, clears lockout). Blocking.
pub fn reset_password(store: &Store, user_id: &str, password: &str) -> Result<(), String> {
    crypto::check_password(password)?;
    let hash = crypto::hash_password(password).map_err(|e| e.to_string())?;
    store
        .set_password(user_id, &hash)
        .map_err(|e| e.to_string())
}

fn session_cookie_header(token: &str, https: bool, max_age_s: i64) -> String {
    if https {
        format!("{SECURE_COOKIE}={token}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={max_age_s}")
    } else {
        format!("{PLAIN_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age_s}")
    }
}

fn clear_cookies(resp: &mut Response) {
    for c in [
        format!("{SECURE_COOKIE}=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0"),
        format!("{PLAIN_COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"),
    ] {
        if let Ok(v) = HeaderValue::from_str(&c) {
            resp.headers_mut().append(header::SET_COOKIE, v);
        }
    }
}

fn too_many(secs: u64, msg: &str) -> Response {
    let mut r = api_error(StatusCode::TOO_MANY_REQUESTS, msg);
    if let Ok(v) = HeaderValue::from_str(&secs.max(1).to_string()) {
        r.headers_mut().insert(header::RETRY_AFTER, v);
    }
    r
}

fn user_json(u: &User) -> serde_json::Value {
    json!({
        "id": u.id,
        "username": u.username,
        "role": u.role,
        "totp_enabled": u.totp_enabled,
    })
}

/// Create a session and answer with its cookie + CSRF token.
fn start_session(st: &AppState, user: &User, origin: &Origin, headers: &HeaderMap) -> Response {
    let token = hub_store::random_token(43);
    let csrf = hub_store::random_token(32);
    let now = now_ms();
    let s = Session {
        user_id: user.id.clone(),
        csrf: csrf.clone(),
        created_at_ms: now,
        expires_at_ms: now + SESSION_TTL_MS,
        last_seen_ms: now,
    };
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|v| crate::util::truncate(v, 200));
    if let Err(e) =
        st.store
            .create_session(&sha256_hex(&token), &s, origin.ip.as_deref(), ua.as_deref())
    {
        return store_err(e);
    }
    let _ = st.store.record_login_success(&user.id, now);
    st.audit(Entry {
        actor: format!("{}:{}", user.role.as_str(), user.username),
        ip: origin.ip.clone(),
        action: "login".into(),
        target: None,
        detail: Some(if origin.public { "public" } else { "local" }.into()),
        ok: true,
    });
    let mut resp = Json(json!({
        "user": user_json(user),
        "csrf": csrf,
        "expires_at_ms": s.expires_at_ms,
        "public": origin.public,
    }))
    .into_response();
    if let Ok(v) = HeaderValue::from_str(&session_cookie_header(
        &token,
        origin.https,
        SESSION_TTL_MS / 1000,
    )) {
        resp.headers_mut().insert(header::SET_COOKIE, v);
    }
    resp
}

fn ip_key(origin: &Origin) -> String {
    format!("login:{}", origin.ip.as_deref().unwrap_or("unknown"))
}

fn failed(st: &AppState, origin: &Origin, who: &str, reason: &str) {
    st.audit(Entry {
        actor: format!("anonymous:{}", crate::util::truncate(who, 40)),
        ip: origin.ip.clone(),
        action: "login.failed".into(),
        target: None,
        detail: Some(reason.into()),
        ok: false,
    });
}

#[derive(Deserialize)]
pub struct LoginBody {
    username: String,
    password: String,
}

/// `POST /auth/login`
pub async fn login(
    State(st): St,
    Extension(origin): Extension<Origin>,
    headers: HeaderMap,
    Json(b): Json<LoginBody>,
) -> Response {
    if let Err(secs) = st.login_limiter.check(&ip_key(&origin), Instant::now()) {
        failed(&st, &origin, &b.username, "rate limited");
        return too_many(
            secs,
            "too many sign-in attempts from this address; wait and try again",
        );
    }
    let store = st.store.clone();
    let username = b.username.trim().to_string();
    let password = b.password;
    let lookup = {
        let username = username.clone();
        tokio::task::spawn_blocking(move || {
            let creds = store.user_credentials(&username).ok().flatten();
            let ok = match &creds {
                Some((_, hash)) => crypto::verify_password(&password, hash),
                None => {
                    // Same work for unknown users: no username oracle by timing.
                    let _ = crypto::verify_password(&password, crypto::dummy_hash());
                    false
                }
            };
            (creds.map(|(u, _)| u), ok)
        })
        .await
    };
    let Ok((user, ok)) = lookup else {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, "login failed");
    };
    let invalid = || api_error(StatusCode::UNAUTHORIZED, "invalid username or password");
    let Some(user) = user else {
        failed(&st, &origin, &username, "unknown user");
        return invalid();
    };
    let now = now_ms();
    if user.locked_until_ms > now {
        failed(&st, &origin, &username, "locked");
        let secs = u64::try_from((user.locked_until_ms - now + 999) / 1000).unwrap_or(1);
        return too_many(
            secs,
            &format!("too many failed sign-ins; this account is locked for {secs}s"),
        );
    }
    if !ok {
        let f = st.store.record_login_failure(&user.id, now);
        failed(&st, &origin, &username, "bad password");
        if let Ok(f) = f {
            if f.locked_until_ms > 0 {
                let secs = u64::try_from((f.locked_until_ms - now + 999) / 1000).unwrap_or(1);
                return too_many(
                    secs,
                    &format!("too many failed sign-ins; this account is locked for {secs}s"),
                );
            }
        }
        return invalid();
    }
    if user.disabled {
        failed(&st, &origin, &username, "disabled");
        return api_error(StatusCode::FORBIDDEN, "this account is disabled");
    }
    if user.totp_enabled {
        let challenge = hub_store::random_token(32);
        let mut map = st.login.challenges.lock();
        let inst = Instant::now();
        map.retain(|_, c| c.expires > inst);
        map.insert(
            sha256_hex(&challenge),
            Challenge {
                user_id: user.id.clone(),
                expires: inst + CHALLENGE_TTL,
                tries: 0,
            },
        );
        return Json(json!({ "totp_required": true, "challenge": challenge })).into_response();
    }
    start_session(&st, &user, &origin, &headers)
}

#[derive(Deserialize)]
pub struct TotpLoginBody {
    challenge: String,
    code: String,
}

/// `POST /auth/login/totp`: second step for accounts with TOTP.
pub async fn login_totp(
    State(st): St,
    Extension(origin): Extension<Origin>,
    headers: HeaderMap,
    Json(b): Json<TotpLoginBody>,
) -> Response {
    if let Err(secs) = st.login_limiter.check(&ip_key(&origin), Instant::now()) {
        return too_many(
            secs,
            "too many sign-in attempts from this address; wait and try again",
        );
    }
    let key = sha256_hex(b.challenge.trim());
    let user_id = {
        let map = st.login.challenges.lock();
        match map.get(&key) {
            Some(c) if c.expires > Instant::now() && c.tries < CHALLENGE_TRIES => c.user_id.clone(),
            _ => {
                return api_error(
                    StatusCode::UNAUTHORIZED,
                    "the sign-in expired; enter your password again",
                )
            }
        }
    };
    let user = match st.store.get_user(&user_id) {
        Ok(u) if !u.disabled => u,
        _ => return api_error(StatusCode::UNAUTHORIZED, "sign-in failed"),
    };
    let secret = st.secrets.get(&totp_secret_id(&user.id)).ok().flatten();
    let now = now_ms();
    let step = secret
        .as_deref()
        .and_then(|s| crypto::totp_verify(s, &b.code, now / 1000));
    let accepted = match step {
        Some(step) => st.store.consume_totp_step(&user.id, step).unwrap_or(false),
        None => false,
    };
    if !accepted {
        let mut map = st.login.challenges.lock();
        if let Some(c) = map.get_mut(&key) {
            c.tries += 1;
            if c.tries >= CHALLENGE_TRIES {
                map.remove(&key);
            }
        }
        drop(map);
        let _ = st.store.record_login_failure(&user.id, now);
        failed(&st, &origin, &user.username, "bad TOTP code");
        return api_error(StatusCode::UNAUTHORIZED, "invalid or already used code");
    }
    st.login.challenges.lock().remove(&key);
    start_session(&st, &user, &origin, &headers)
}

/// `POST /auth/logout`
pub async fn logout(
    State(st): St,
    Extension(origin): Extension<Origin>,
    headers: HeaderMap,
) -> Response {
    if let Some(s) = resolve_session(&st, &headers) {
        if !csrf_ok(&headers, &s) {
            return api_error(StatusCode::FORBIDDEN, "missing or invalid CSRF token");
        }
        let _ = st.store.delete_session(&s.id_hash);
        st.audit(Entry {
            actor: format!("{}:{}", s.user.role.as_str(), s.user.username),
            ip: origin.ip.clone(),
            action: "logout".into(),
            ok: true,
            ..Default::default()
        });
    }
    let mut resp = StatusCode::NO_CONTENT.into_response();
    clear_cookies(&mut resp);
    resp
}

/// `GET /auth/session`: the signed-in user and the CSRF token, or 401.
pub async fn session(
    State(st): St,
    Extension(origin): Extension<Origin>,
    headers: HeaderMap,
) -> Response {
    match resolve_session(&st, &headers) {
        Some(s) => Json(json!({
            "user": user_json(&s.user),
            "csrf": s.csrf,
            "expires_at_ms": s.expires_at_ms,
            "public": origin.public,
        }))
        .into_response(),
        None => api_error(StatusCode::UNAUTHORIZED, "not signed in"),
    }
}

// ------------------------------------------------------------ /api/users

/// `GET /api/users`
pub async fn list(State(st): St) -> Response {
    let users = match st.store.list_users() {
        Ok(u) => u,
        Err(e) => return store_err(e),
    };
    let keys = st.store.list_keys(None).unwrap_or_default();
    let out: Vec<_> = users
        .iter()
        .map(|u| {
            let mut v = serde_json::to_value(u).unwrap_or_default();
            let n = keys
                .iter()
                .filter(|k| k.user_id.as_deref() == Some(&u.id) && k.revoked_at_ms.is_none())
                .count();
            v["keys"] = json!(n);
            v["sessions"] = json!(st.store.session_count(&u.id).unwrap_or(0));
            v
        })
        .collect();
    Json(out).into_response()
}

#[derive(Deserialize)]
pub struct NewUser {
    username: String,
    password: String,
    #[serde(default)]
    role: Option<UserRole>,
}

/// `POST /api/users`: basic users; an owner only while none exists.
pub async fn create(State(st): St, Json(b): Json<NewUser>) -> Response {
    let role = b.role.unwrap_or(UserRole::User);
    if role == UserRole::Owner && matches!(st.store.owner(), Ok(Some(_))) {
        return api_error(StatusCode::CONFLICT, "an owner account already exists");
    }
    let store = st.store.clone();
    match tokio::task::spawn_blocking(move || create_user(&store, &b.username, &b.password, role))
        .await
    {
        Ok(Ok(u)) => (StatusCode::CREATED, Json(u)).into_response(),
        Ok(Err(e)) => api_error(StatusCode::BAD_REQUEST, e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UserPatch {
    disabled: Option<bool>,
    password: Option<String>,
    unlock: bool,
    reset_totp: bool,
}

/// `PATCH /api/users/{id}`: disable/enable, reset password, unlock, reset TOTP.
pub async fn update(State(st): St, Path(id): Path<String>, Json(b): Json<UserPatch>) -> Response {
    let user = match st.store.find_user(&id) {
        Ok(u) => u,
        Err(e) => return store_err(e),
    };
    if let Some(d) = b.disabled {
        if d && user.role == UserRole::Owner {
            return api_error(
                StatusCode::BAD_REQUEST,
                "the owner account cannot be disabled",
            );
        }
        if let Err(e) = st.store.set_user_disabled(&user.id, d) {
            return store_err(e);
        }
    }
    if let Some(p) = b.password {
        let store = st.store.clone();
        let uid = user.id.clone();
        match tokio::task::spawn_blocking(move || reset_password(&store, &uid, &p)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return api_error(StatusCode::BAD_REQUEST, e),
            Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }
    if b.unlock {
        let _ = st.store.unlock_user(&user.id);
    }
    if b.reset_totp {
        let _ = st.store.set_totp_enabled(&user.id, false);
        let _ = st.secrets.delete(&totp_secret_id(&user.id));
    }
    match st.store.get_user(&user.id) {
        Ok(u) => Json(u).into_response(),
        Err(e) => store_err(e),
    }
}

/// `DELETE /api/users/{id}`: deletes the user, their sessions and keys.
pub async fn delete(State(st): St, Path(id): Path<String>) -> Response {
    let user = match st.store.find_user(&id) {
        Ok(u) => u,
        Err(e) => return store_err(e),
    };
    if user.role == UserRole::Owner {
        return api_error(
            StatusCode::BAD_REQUEST,
            "the owner account cannot be deleted",
        );
    }
    let keys = st.store.list_keys(Some(&user.id)).unwrap_or_default();
    if let Err(e) = st.store.delete_user(&user.id) {
        return store_err(e);
    }
    for k in keys {
        st.key_limiter.forget(&k.id);
    }
    let _ = st.secrets.delete(&totp_secret_id(&user.id));
    StatusCode::NO_CONTENT.into_response()
}

// ---------------------------------------------------------------- TOTP

fn totp_setup_for(st: &AppState, user: &User) -> Response {
    let secret = crypto::new_totp_secret();
    let uri = crypto::otpauth_uri(&secret, &user.username);
    let mut m = st.login.enrol.lock();
    let now = Instant::now();
    m.retain(|_, (_, t)| *t > now);
    m.insert(user.id.clone(), (secret.clone(), now + ENROL_TTL));
    Json(json!({ "secret": secret, "uri": uri })).into_response()
}

fn totp_enable_for(st: &AppState, user: &User, code: &str) -> Response {
    let pending = st.login.enrol.lock().get(&user.id).cloned();
    let Some((secret, _)) = pending.filter(|(_, t)| *t > Instant::now()) else {
        return api_error(StatusCode::BAD_REQUEST, "start TOTP setup first");
    };
    let Some(step) = crypto::totp_verify(&secret, code, now_ms() / 1000) else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "that code does not match; check the device clock",
        );
    };
    if let Err(e) = st.secrets.set(&totp_secret_id(&user.id), &secret) {
        return store_err(e);
    }
    if let Err(e) = st.store.set_totp_enabled(&user.id, true) {
        return store_err(e);
    }
    let _ = st.store.consume_totp_step(&user.id, step);
    st.login.enrol.lock().remove(&user.id);
    Json(json!({ "totp_enabled": true })).into_response()
}

#[derive(Deserialize)]
pub struct CodeBody {
    code: String,
}

/// `POST /api/users/{id}/totp/setup` (owner)
pub async fn user_totp_setup(State(st): St, Path(id): Path<String>) -> Response {
    match st.store.find_user(&id) {
        Ok(u) => totp_setup_for(&st, &u),
        Err(e) => store_err(e),
    }
}

/// `POST /api/users/{id}/totp/enable` (owner)
pub async fn user_totp_enable(
    State(st): St,
    Path(id): Path<String>,
    Json(b): Json<CodeBody>,
) -> Response {
    match st.store.find_user(&id) {
        Ok(u) => totp_enable_for(&st, &u, &b.code),
        Err(e) => store_err(e),
    }
}

fn me(p: &Principal) -> Result<User, Response> {
    p.session().map(|s| s.user.clone()).ok_or_else(|| {
        api_error(
            StatusCode::BAD_REQUEST,
            "sign in with an account to use /api/me (the admin token has no account)",
        )
    })
}

/// `GET /api/me`
pub async fn me_get(Extension(p): Extension<Principal>) -> Response {
    match me(&p) {
        Ok(u) => Json(u).into_response(),
        Err(r) => r,
    }
}

/// `POST /api/me/totp/setup`
pub async fn me_totp_setup(State(st): St, Extension(p): Extension<Principal>) -> Response {
    match me(&p) {
        Ok(u) => totp_setup_for(&st, &u),
        Err(r) => r,
    }
}

/// `POST /api/me/totp/enable`
pub async fn me_totp_enable(
    State(st): St,
    Extension(p): Extension<Principal>,
    Json(b): Json<CodeBody>,
) -> Response {
    match me(&p) {
        Ok(u) => totp_enable_for(&st, &u, &b.code),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
pub struct PasswordBody {
    current: String,
    #[serde(default)]
    new: Option<String>,
}

async fn verify_current(st: &AppState, user: &User, current: String) -> bool {
    let store = st.store.clone();
    let uid = user.id.clone();
    tokio::task::spawn_blocking(move || {
        store
            .password_hash(&uid)
            .map(|h| crypto::verify_password(&current, &h))
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

/// `POST /api/me/totp/disable {current}`: needs the password.
pub async fn me_totp_disable(
    State(st): St,
    Extension(p): Extension<Principal>,
    Json(b): Json<PasswordBody>,
) -> Response {
    let u = match me(&p) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !verify_current(&st, &u, b.current).await {
        return api_error(StatusCode::FORBIDDEN, "current password is wrong");
    }
    let _ = st.store.set_totp_enabled(&u.id, false);
    let _ = st.secrets.delete(&totp_secret_id(&u.id));
    Json(json!({ "totp_enabled": false })).into_response()
}

/// `POST /api/me/password {current, new}`: ends every session (sign in again).
pub async fn me_password(
    State(st): St,
    Extension(p): Extension<Principal>,
    Json(b): Json<PasswordBody>,
) -> Response {
    let u = match me(&p) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if !verify_current(&st, &u, b.current).await {
        return api_error(StatusCode::FORBIDDEN, "current password is wrong");
    }
    let Some(new) = b.new else {
        return api_error(StatusCode::BAD_REQUEST, "missing new password");
    };
    let store = st.store.clone();
    match tokio::task::spawn_blocking(move || reset_password(&store, &u.id, &new)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => api_error(StatusCode::BAD_REQUEST, e),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
