//! Static web dashboard at `/`: `NINEAIHUB_UI_DIR` (a built `apps/desktop/dist`)
//! wins; otherwise the build embedded with the `embed-ui` cargo feature.

use std::sync::Arc;

use axum::Router as AxumRouter;

use crate::state::AppState;
use crate::UI_DIR_ENV;

fn ui_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(UI_DIR_ENV)
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
}

/// Whether a web UI is embedded in this binary.
pub fn embedded() -> bool {
    cfg!(embedded_ui)
}

/// Whether `/` serves the web dashboard.
pub fn served() -> bool {
    ui_dir().is_some_and(|d| d.join("index.html").is_file()) || embedded()
}

/// Add the UI fallback to `app` when a UI is available.
pub fn attach(app: AxumRouter<Arc<AppState>>) -> AxumRouter<Arc<AppState>> {
    if let Some(dir) = ui_dir() {
        let index = dir.join("index.html");
        if index.is_file() {
            tracing::info!(dir = %dir.display(), "serving web UI at /");
            let serve = tower_http::services::ServeDir::new(&dir)
                .fallback(tower_http::services::ServeFile::new(index));
            return app.fallback_service(serve);
        }
        tracing::warn!(dir = %dir.display(), "{UI_DIR_ENV} has no index.html; UI not served");
    }
    #[cfg(embedded_ui)]
    {
        tracing::debug!("serving embedded web UI at /");
        app.fallback(embedded_ui::serve)
    }
    #[cfg(not(embedded_ui))]
    app
}

#[cfg(embedded_ui)]
mod embedded_ui {
    use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
    use axum::response::{IntoResponse, Response};
    use include_dir::{include_dir, Dir};

    static DIST: Dir<'static> = include_dir!("$NINEAIHUB_EMBEDDED_UI_DIR");

    fn file(path: &str, body: &'static [u8]) -> Response {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let mut resp = body.into_response();
        let h = resp.headers_mut();
        if let Ok(v) = HeaderValue::from_str(mime.as_ref()) {
            h.insert(header::CONTENT_TYPE, v);
        }
        // Vite assets are content-hashed; the HTML shell must revalidate.
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
        resp
    }

    pub async fn serve(method: Method, uri: Uri) -> Response {
        if method != Method::GET && method != Method::HEAD {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }
        let path = uri.path().trim_start_matches('/');
        if !path.is_empty() && !path.contains("..") {
            if let Some(f) = DIST.get_file(path) {
                return file(path, f.contents());
            }
            // A missing asset is a 404; anything else is an SPA route.
            if path.rsplit('/').next().is_some_and(|l| l.contains('.')) {
                return StatusCode::NOT_FOUND.into_response();
            }
        }
        match DIST.get_file("index.html") {
            Some(f) => file("index.html", f.contents()),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }
}
