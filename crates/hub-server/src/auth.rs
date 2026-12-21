//! Local API key check for proxy (`/v1/*`) and admin (`/api/*`) routes.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_ir::WireFormat;

use crate::state::AppState;
use crate::util::{api_error, ct_eq};

fn bearer(req: &Request) -> Option<&str> {
    let v = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    let v = v.trim();
    let (scheme, token) = v.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        Some(token.trim())
    } else {
        None
    }
}

fn x_api_key(req: &Request) -> Option<&str> {
    req.headers().get("x-api-key")?.to_str().ok().map(str::trim)
}

pub async fn require_key(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }
    let path = req.uri().path();
    let is_api = path == "/api" || path.starts_with("/api/");
    let is_proxy = path == "/v1" || path.starts_with("/v1/");
    if !is_api && !is_proxy {
        // /health and static UI assets.
        return next.run(req).await;
    }
    let key = state.api_key();
    let ok = if is_api {
        bearer(&req).is_some_and(|t| ct_eq(t, &key))
    } else {
        bearer(&req).is_some_and(|t| ct_eq(t, &key))
            || x_api_key(&req).is_some_and(|t| ct_eq(t, &key))
    };
    if ok {
        return next.run(req).await;
    }
    if is_api {
        return api_error(
            StatusCode::UNAUTHORIZED,
            "missing or invalid local API key (Authorization: Bearer <key>)",
        );
    }
    let format = if path.starts_with("/v1/messages") {
        WireFormat::AnthropicMessages
    } else {
        WireFormat::OpenaiChat
    };
    let msg = "invalid 9AIHub API key: send the local key (`9aihub key --show`) as \
               `Authorization: Bearer <key>` or `x-api-key`";
    (
        StatusCode::UNAUTHORIZED,
        Json(hub_translate::encode_error(format, 401, msg)),
    )
        .into_response()
}
