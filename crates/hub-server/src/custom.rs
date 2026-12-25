//! Custom OpenAI-/Anthropic-compatible endpoints created from the desktop app
//! (`POST /api/custom-providers`). Each one is a regular provider TOML file in
//! `<config_dir>/providers/custom-<slug>.toml`, so it survives restarts and can be
//! edited by hand like any other user provider file.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hub_ir::WireFormat;
use hub_registry::{AuthKind, Capability, ModelInfo, Provider, Registry};
use hub_router::PROFILE_PREFIX;
use serde::{Deserialize, Serialize};

use crate::admin::{self, store_err};
use crate::state::AppState;
use crate::util::api_error;

/// Every provider created from the app has an id starting with this.
pub const CUSTOM_PREFIX: &str = "custom-";
/// Tier shown for custom endpoints (the registry accepts any tier string).
pub const CUSTOM_TIER: &str = "custom";

const MAX_NAME: usize = 64;
const MAX_SLUG: usize = 40;
const MAX_MODELS: usize = 200;
const MAX_MODEL_ID: usize = 200;
const DEFAULT_CONTEXT: u64 = 128_000;

type St = State<Arc<AppState>>;

#[derive(Deserialize)]
pub struct NewModel {
    id: String,
    #[serde(default)]
    context: Option<u64>,
    #[serde(default)]
    input_per_mtok: Option<f64>,
    #[serde(default)]
    output_per_mtok: Option<f64>,
    /// Defaults to `["tools", "streaming"]`.
    #[serde(default)]
    caps: Option<Vec<Capability>>,
}

#[derive(Deserialize)]
pub struct NewCustomProvider {
    name: String,
    wire: String,
    base_url: String,
    #[serde(default)]
    models: Vec<NewModel>,
    #[serde(default)]
    api_key: Option<String>,
}

#[derive(Serialize)]
struct Created {
    provider: Provider,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<hub_store::Account>,
}

/// `custom-<slug>` where slug is `[a-z0-9-]`, no leading/trailing/double dashes.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= MAX_SLUG {
            break;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "endpoint".into()
    } else {
        out
    }
}

/// Whether `id` names a provider created from the app (and is safe as a file stem).
pub fn is_custom_id(id: &str) -> bool {
    id.strip_prefix(CUSTOM_PREFIX).is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

fn bad(msg: impl Into<String>) -> Response {
    api_error(StatusCode::BAD_REQUEST, msg)
}

fn build_provider(body: &NewCustomProvider, id: String) -> Result<Provider, Response> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(bad("name must not be empty"));
    }
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(bad(format!(
            "name must be at most {MAX_NAME} printable characters"
        )));
    }
    let wire = match body.wire.trim() {
        "openai-chat" => WireFormat::OpenaiChat,
        "anthropic-messages" => WireFormat::AnthropicMessages,
        _ => {
            return Err(bad(
                "wire must be \"openai-chat\" or \"anthropic-messages\"",
            ))
        }
    };
    let base_url = match reqwest::Url::parse(body.base_url.trim()) {
        Ok(u)
            if (u.scheme() == "http" || u.scheme() == "https")
                && u.host_str().is_some_and(|h| !h.is_empty())
                && u.query().is_none()
                && u.fragment().is_none()
                && u.username().is_empty()
                && u.password().is_none() =>
        {
            let s = u.as_str().trim_end_matches('/');
            // Like the built-in files, the base excludes the version segment.
            s.strip_suffix("/v1").unwrap_or(s).to_string()
        }
        _ => return Err(bad(
            "base_url must be an http:// or https:// URL without credentials, query or fragment",
        )),
    };
    if body.models.is_empty() {
        return Err(bad("add at least one model id"));
    }
    if body.models.len() > MAX_MODELS {
        return Err(bad(format!("at most {MAX_MODELS} models")));
    }
    let mut models = Vec::with_capacity(body.models.len());
    for m in &body.models {
        let mid = m.id.trim();
        if mid.is_empty()
            || mid.len() > MAX_MODEL_ID
            || mid.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(bad(format!(
                "model id '{mid}' must be 1-{MAX_MODEL_ID} characters without spaces"
            )));
        }
        let price = |v: Option<f64>, field: &str| -> Result<f64, Response> {
            match v {
                None => Ok(0.0),
                Some(p) if p.is_finite() && p >= 0.0 => Ok(p),
                Some(_) => Err(bad(format!("model '{mid}': {field} must be >= 0"))),
            }
        };
        let context = m.context.unwrap_or(DEFAULT_CONTEXT);
        if context == 0 {
            return Err(bad(format!("model '{mid}': context must be > 0")));
        }
        models.push(ModelInfo {
            id: mid.to_string(),
            name: None,
            context,
            max_output: None,
            input_per_mtok: price(m.input_per_mtok, "input_per_mtok")?,
            output_per_mtok: price(m.output_per_mtok, "output_per_mtok")?,
            cache_read_per_mtok: None,
            cache_write_per_mtok: None,
            caps: m
                .caps
                .clone()
                .unwrap_or_else(|| vec![Capability::Tools, Capability::Streaming]),
            aliases: Vec::new(),
            history_immutable: false,
        });
    }
    let has_key = body
        .api_key
        .as_deref()
        .is_some_and(|k| !k.trim().is_empty());
    let mut headers = BTreeMap::new();
    if wire == WireFormat::AnthropicMessages {
        headers.insert("anthropic-version".to_string(), "2023-06-01".to_string());
    }
    // No key → a keyless endpoint (LM Studio, vLLM, llama.cpp on the LAN, ...).
    let auth = match (wire, has_key) {
        (_, false) => AuthKind::None,
        (WireFormat::AnthropicMessages, true) => AuthKind::Header {
            header: "x-api-key".into(),
        },
        (_, true) => AuthKind::Bearer,
    };
    Ok(Provider {
        id,
        name: name.to_string(),
        wire,
        base_url,
        auth,
        headers,
        docs: None,
        key_url: None,
        signup_url: None,
        path: None,
        tier: CUSTOM_TIER.into(),
        // Compatible servers usually expose more models than the user lists.
        open_catalog: true,
        models,
        kind: hub_registry::ProviderKind::Http,
        bridge: None,
        free_tier: None,
    })
}

/// Registry with `p` added (or, when `p` is None, without `remove`).
fn derive_registry(cur: &Registry, add: Option<Provider>, remove: Option<&str>) -> Registry {
    let mut reg = Registry::default();
    for p in cur.providers() {
        if Some(p.id.as_str()) != remove {
            reg.insert(p.clone());
        }
    }
    if let Some(p) = add {
        reg.insert(p);
    }
    reg
}

fn write_atomic(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".custom-{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub async fn create(State(st): St, Json(body): Json<NewCustomProvider>) -> Response {
    let _guard = st.provider_files.lock();
    let registry = st.registry();
    let base_slug = slugify(&body.name);
    let mut id = format!("{CUSTOM_PREFIX}{base_slug}");
    let mut n = 2;
    while registry.get(&id).is_some() || st.paths.providers_dir.join(format!("{id}.toml")).exists()
    {
        id = format!("{CUSTOM_PREFIX}{base_slug}-{n}");
        n += 1;
    }
    let provider = match build_provider(&body, id.clone()) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let toml_body = match toml::to_string(&provider) {
        Ok(s) => s,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let src = format!(
        "# Custom endpoint created from the 9AIHub app. Safe to edit; restart or re-save to apply.\n{toml_body}"
    );
    let file = format!("{id}.toml");
    // Round-trip through the same parser the registry uses at startup.
    let provider = match Registry::parse_provider(&file, &src) {
        Ok(p) => p,
        Err(e) => return bad(e.to_string()),
    };
    let path = st.paths.providers_dir.join(&file);
    if let Err(e) = write_atomic(&path, &src) {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("cannot write {}: {e}", path.display()),
        );
    }
    st.set_registry(Arc::new(derive_registry(
        &registry,
        Some(provider.clone()),
        None,
    )));
    tracing::info!(provider = %id, "custom provider created");

    let api_key = body
        .api_key
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty());
    let account = match admin::create_account(&st, &provider, None, api_key, None) {
        Ok(a) => a,
        Err(r) => {
            // Keep the provider: the user can add an account from the drawer.
            tracing::warn!(provider = %id, "custom provider created but its account was not");
            return r;
        }
    };
    (
        StatusCode::CREATED,
        Json(Created {
            provider,
            account: Some(account),
        }),
    )
        .into_response()
}

/// Profiles / model_map entries that still point at `id`.
fn references(st: &AppState, id: &str) -> Vec<String> {
    let cfg = st.router_config();
    let prefix = format!("{id}/");
    let mut out = Vec::new();
    for p in &cfg.profiles {
        if p.tiers
            .iter()
            .flat_map(|t| &t.targets)
            .any(|t| t.starts_with(&prefix))
        {
            out.push(format!("profile {PROFILE_PREFIX}{}", p.id));
        }
    }
    for (pat, target) in &cfg.model_map {
        if target.starts_with(&prefix) {
            out.push(format!("model_map '{pat}'"));
        }
    }
    out
}

pub async fn delete(State(st): St, Path(id): Path<String>) -> Response {
    if !is_custom_id(&id) {
        return bad(format!(
            "only providers created from the app ({CUSTOM_PREFIX}…) can be deleted"
        ));
    }
    let _guard = st.provider_files.lock();
    let path = st.paths.providers_dir.join(format!("{id}.toml"));
    let registry = st.registry();
    if registry.get(&id).is_none() && !path.exists() {
        return api_error(StatusCode::NOT_FOUND, format!("unknown provider: {id}"));
    }
    let refs = references(&st, &id);
    if !refs.is_empty() {
        return api_error(
            StatusCode::CONFLICT,
            format!(
                "{id} is still used by {}; remove it there first",
                refs.join(", ")
            ),
        );
    }
    if let Err(e) = std::fs::remove_file(&path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("cannot remove {}: {e}", path.display()),
            );
        }
    }
    for acc in st.accounts().into_iter().filter(|a| a.provider == id) {
        if let Err(e) = st.store.delete_account(&acc.id) {
            return store_err(e);
        }
        if let Err(e) = st.secrets.delete(&acc.id) {
            tracing::warn!(account = %acc.id, error = %e, "could not delete secret");
        }
        st.forget_secret(&acc.id);
    }
    st.reload_accounts();
    st.set_registry(Arc::new(derive_registry(&registry, None, Some(&id))));
    tracing::info!(provider = %id, "custom provider deleted");
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("My LM Studio"), "my-lm-studio");
        assert_eq!(slugify("../../etc/passwd"), "etc-passwd");
        assert_eq!(slugify("  ---  "), "endpoint");
        assert_eq!(slugify("Ünïcode Box!"), "n-code-box");
        assert!(slugify(&"a".repeat(100)).len() <= MAX_SLUG);
    }

    #[test]
    fn custom_ids() {
        assert!(is_custom_id("custom-lm-studio"));
        assert!(!is_custom_id("custom-"));
        assert!(!is_custom_id("openai"));
        assert!(!is_custom_id("custom-../x"));
        assert!(!is_custom_id("custom-A"));
    }
}
