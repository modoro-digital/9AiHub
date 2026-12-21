//! Declarative provider + model catalog. Built-in providers are TOML files in
//! `/providers` embedded at compile time; users can add/override providers by
//! dropping TOML files in `<config_dir>/providers/`.
//!
//! CONTRACT: [`Registry`], [`Provider`], [`ModelInfo`], [`AuthKind`], [`Capability`].
#![forbid(unsafe_code)]

use hub_ir::{Usage, WireFormat};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("{file}: {message}")]
    Parse { file: String, message: String },
    #[error("{file}: invalid provider: {message}")]
    Invalid { file: String, message: String },
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Tools,
    Vision,
    Streaming,
    Thinking,
    PromptCache,
}

/// How the API key is sent upstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthKind {
    /// `Authorization: Bearer <key>`
    Bearer,
    /// Custom header, e.g. `x-api-key` (Anthropic) or `x-goog-api-key` (Gemini).
    Header { header: String },
    /// No auth (local servers such as Ollama).
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Context window in tokens.
    pub context: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    /// USD per 1M input tokens. 0 for free/local.
    #[serde(default)]
    pub input_per_mtok: f64,
    #[serde(default)]
    pub output_per_mtok: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_per_mtok: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_per_mtok: Option<f64>,
    #[serde(default)]
    pub caps: Vec<Capability>,
    /// Alternative ids clients may send (e.g. dated snapshots).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}

impl ModelInfo {
    pub fn has(&self, cap: Capability) -> bool {
        self.caps.contains(&cap)
    }
}

/// How 9AIHub talks to a provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    /// HTTP API in one of the [`WireFormat`]s (every key-based provider).
    #[default]
    Http,
    /// The user's own installed vendor CLI, spawned per request (ADR-009).
    /// `wire` and `base_url` are ignored; see [`BridgeDef`].
    CliBridge,
}

/// Vendors whose CLI stream format the bridge understands.
pub const BRIDGE_VENDORS: &[&str] = &["claude", "codex", "gemini"];

/// `[bridge]` table of a `kind = "cli-bridge"` provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeDef {
    /// Stream format / flag set: one of [`BRIDGE_VENDORS`].
    pub vendor: String,
    /// Executable name looked up on `PATH` (e.g. `claude`).
    pub command: String,
    /// Command the user runs to sign in, shown in errors (e.g. `claude login`).
    pub login: String,
    /// Vendor terms the user is responsible for (shown in the UI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    /// `http` (default) or `cli-bridge`.
    #[serde(default)]
    pub kind: ProviderKind,
    /// Upstream wire format (ignored for `cli-bridge`).
    #[serde(default = "default_wire")]
    pub wire: WireFormat,
    /// Upstream base URL (empty for `cli-bridge`).
    #[serde(default)]
    pub base_url: String,
    pub auth: AuthKind,
    /// Extra static headers (e.g. `anthropic-version`).
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs: Option<String>,
    /// URL where users create API keys (shown in the UI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_url: Option<String>,
    /// "subscription" | "paid" | "cheap" | "free" | "local" — default tier hint for profiles.
    #[serde(default = "default_tier")]
    pub tier: String,
    /// Allow routing to model ids not listed in `models` (e.g. OpenRouter, Ollama).
    #[serde(default)]
    pub open_catalog: bool,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
    /// Present only for `kind = "cli-bridge"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<BridgeDef>,
}

fn default_wire() -> WireFormat {
    WireFormat::OpenaiChat
}

fn default_tier() -> String {
    "paid".into()
}

impl Provider {
    /// A `cli-bridge` provider (ADR-009).
    pub fn is_bridge(&self) -> bool {
        self.kind == ProviderKind::CliBridge
    }

    /// Listed model whose id or one of its aliases matches `id` (ASCII case-insensitive).
    /// Open-catalog providers still only return listed models here.
    pub fn model(&self, id: &str) -> Option<&ModelInfo> {
        self.models
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(id))
            .or_else(|| {
                self.models
                    .iter()
                    .find(|m| m.aliases.iter().any(|a| a.eq_ignore_ascii_case(id)))
            })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    providers: BTreeMap<String, Provider>,
}

/// Built-in provider files, embedded at compile time. Keep in sync with `/providers`
/// (a test asserts this list matches the directory contents).
pub const BUILTIN_PROVIDER_FILES: &[(&str, &str)] = &[
    (
        "anthropic.toml",
        include_str!("../../../providers/anthropic.toml"),
    ),
    (
        "cerebras.toml",
        include_str!("../../../providers/cerebras.toml"),
    ),
    (
        "chutes.toml",
        include_str!("../../../providers/chutes.toml"),
    ),
    (
        "claude-cli.toml",
        include_str!("../../../providers/claude-cli.toml"),
    ),
    (
        "codex-cli.toml",
        include_str!("../../../providers/codex-cli.toml"),
    ),
    (
        "cohere.toml",
        include_str!("../../../providers/cohere.toml"),
    ),
    (
        "dashscope.toml",
        include_str!("../../../providers/dashscope.toml"),
    ),
    (
        "deepseek.toml",
        include_str!("../../../providers/deepseek.toml"),
    ),
    (
        "fireworks.toml",
        include_str!("../../../providers/fireworks.toml"),
    ),
    (
        "gemini.toml",
        include_str!("../../../providers/gemini.toml"),
    ),
    (
        "gemini-cli.toml",
        include_str!("../../../providers/gemini-cli.toml"),
    ),
    ("groq.toml", include_str!("../../../providers/groq.toml")),
    (
        "hyperbolic.toml",
        include_str!("../../../providers/hyperbolic.toml"),
    ),
    (
        "minimax.toml",
        include_str!("../../../providers/minimax.toml"),
    ),
    (
        "mistral.toml",
        include_str!("../../../providers/mistral.toml"),
    ),
    (
        "moonshot.toml",
        include_str!("../../../providers/moonshot.toml"),
    ),
    (
        "nebius.toml",
        include_str!("../../../providers/nebius.toml"),
    ),
    (
        "nvidia.toml",
        include_str!("../../../providers/nvidia.toml"),
    ),
    (
        "ollama.toml",
        include_str!("../../../providers/ollama.toml"),
    ),
    (
        "openai.toml",
        include_str!("../../../providers/openai.toml"),
    ),
    (
        "openrouter.toml",
        include_str!("../../../providers/openrouter.toml"),
    ),
    (
        "siliconflow.toml",
        include_str!("../../../providers/siliconflow.toml"),
    ),
    (
        "together.toml",
        include_str!("../../../providers/together.toml"),
    ),
    ("xai.toml", include_str!("../../../providers/xai.toml")),
    ("zai.toml", include_str!("../../../providers/zai.toml")),
];

fn invalid(file: &str, message: impl Into<String>) -> RegistryError {
    RegistryError::Invalid {
        file: file.to_string(),
        message: message.into(),
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn check_price(file: &str, model: &str, field: &str, v: f64) -> Result<(), RegistryError> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        Err(invalid(
            file,
            format!("model '{model}': {field} must be a finite number >= 0"),
        ))
    }
}

fn validate(file: &str, p: &mut Provider) -> Result<(), RegistryError> {
    if !valid_id(&p.id) {
        return Err(invalid(
            file,
            format!("id '{}' must match [a-z0-9-]+", p.id),
        ));
    }
    if p.name.trim().is_empty() {
        return Err(invalid(file, "name must not be empty"));
    }
    if p.wire == WireFormat::OpenaiResponses {
        // Client-side format only (ADR-006); no upstream executor speaks it.
        return Err(invalid(
            file,
            "wire 'openai-responses' is a client format; use openai-chat, anthropic-messages or gemini",
        ));
    }
    if p.kind == ProviderKind::CliBridge {
        return validate_bridge(file, p);
    }
    if p.bridge.is_some() {
        return Err(invalid(file, "[bridge] requires kind = \"cli-bridge\""));
    }
    let trimmed = p.base_url.trim().trim_end_matches('/').to_string();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(invalid(
            file,
            format!(
                "base_url '{}' must start with http:// or https://",
                p.base_url
            ),
        ));
    }
    if trimmed == "http:/" || trimmed == "https:/" || trimmed.ends_with("://") {
        return Err(invalid(file, "base_url has no host"));
    }
    p.base_url = trimmed;
    if let AuthKind::Header { header } = &p.auth {
        if header.trim().is_empty() {
            return Err(invalid(file, "auth header name must not be empty"));
        }
    }
    validate_models(file, p)
}

fn validate_bridge(file: &str, p: &mut Provider) -> Result<(), RegistryError> {
    let Some(b) = &p.bridge else {
        return Err(invalid(
            file,
            "kind = \"cli-bridge\" needs a [bridge] table",
        ));
    };
    if !BRIDGE_VENDORS.contains(&b.vendor.as_str()) {
        return Err(invalid(
            file,
            format!(
                "bridge vendor '{}' must be one of {}",
                b.vendor,
                BRIDGE_VENDORS.join(", ")
            ),
        ));
    }
    if b.command.trim().is_empty() || b.login.trim().is_empty() {
        return Err(invalid(file, "bridge command and login must not be empty"));
    }
    if !p.base_url.trim().is_empty() {
        return Err(invalid(file, "a cli-bridge provider has no base_url"));
    }
    if p.auth != AuthKind::None {
        return Err(invalid(
            file,
            "a cli-bridge provider has auth = { kind = \"none\" }: the CLI signs in by itself",
        ));
    }
    if p.models
        .iter()
        .any(|m| m.input_per_mtok != 0.0 || m.output_per_mtok != 0.0)
    {
        return Err(invalid(
            file,
            "cli-bridge models are priced at 0 (subscription)",
        ));
    }
    validate_models(file, p)
}

fn validate_models(file: &str, p: &Provider) -> Result<(), RegistryError> {
    let mut seen: Vec<String> = Vec::new();
    for m in &p.models {
        if m.id.trim().is_empty() {
            return Err(invalid(file, "model id must not be empty"));
        }
        if m.context == 0 {
            return Err(invalid(
                file,
                format!("model '{}': context must be > 0", m.id),
            ));
        }
        check_price(file, &m.id, "input_per_mtok", m.input_per_mtok)?;
        check_price(file, &m.id, "output_per_mtok", m.output_per_mtok)?;
        if let Some(v) = m.cache_read_per_mtok {
            check_price(file, &m.id, "cache_read_per_mtok", v)?;
        }
        if let Some(v) = m.cache_write_per_mtok {
            check_price(file, &m.id, "cache_write_per_mtok", v)?;
        }
        for name in std::iter::once(&m.id).chain(m.aliases.iter()) {
            let key = name.to_ascii_lowercase();
            if seen.contains(&key) {
                return Err(invalid(
                    file,
                    format!("duplicate model id or alias '{name}'"),
                ));
            }
            seen.push(key);
        }
    }
    Ok(())
}

impl Registry {
    /// Built-in providers embedded from `/providers/*.toml`.
    ///
    /// Built-in files are validated by tests; a file that somehow fails to parse
    /// is skipped rather than panicking.
    pub fn builtin() -> Self {
        let mut reg = Registry::default();
        for (file, src) in BUILTIN_PROVIDER_FILES {
            if let Ok(p) = Self::parse_provider(file, src) {
                reg.insert(p);
            }
        }
        reg
    }

    /// Built-ins plus user files from `dir` (same id overrides built-in).
    /// A missing `dir` is not an error. Files are applied in file-name order.
    pub fn with_overrides(dir: &Path) -> Result<Self, RegistryError> {
        let mut reg = Self::builtin();
        if !dir.exists() {
            return Ok(reg);
        }
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            let is_toml = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"));
            if is_toml && path.is_file() {
                files.push(path);
            }
        }
        files.sort();
        for path in files {
            let src = std::fs::read_to_string(&path)?;
            let p = Self::parse_provider(&path.display().to_string(), &src)?;
            reg.insert(p);
        }
        Ok(reg)
    }

    /// Parse and validate one provider file. `file` is only used in error messages.
    pub fn parse_provider(file: &str, toml_src: &str) -> Result<Provider, RegistryError> {
        let mut p: Provider = toml::from_str(toml_src).map_err(|e| RegistryError::Parse {
            file: file.to_string(),
            message: e.to_string(),
        })?;
        validate(file, &mut p)?;
        Ok(p)
    }
    pub fn insert(&mut self, p: Provider) {
        self.providers.insert(p.id.clone(), p);
    }
    pub fn get(&self, id: &str) -> Option<&Provider> {
        self.providers.get(id)
    }
    pub fn providers(&self) -> impl Iterator<Item = &Provider> {
        self.providers.values()
    }
    /// Find providers that list `model_id` (or alias). Order: registry order.
    pub fn find_model(&self, model_id: &str) -> Vec<(&Provider, &ModelInfo)> {
        self.providers
            .values()
            .filter_map(|p| p.model(model_id).map(|m| (p, m)))
            .collect()
    }
    /// Cost in USD for `usage` on provider/model. Unknown model → 0.0.
    ///
    /// `input_tokens` is treated as including cache reads (OpenAI convention); cache
    /// reads are billed at `cache_read_per_mtok` (or the input price), cache writes at
    /// `cache_write_per_mtok` (or 1.25× input).
    pub fn cost(&self, provider: &str, model: &str, usage: &Usage) -> f64 {
        let Some(m) = self.get(provider).and_then(|p| p.model(model)) else {
            return 0.0;
        };
        let input = m.input_per_mtok;
        let uncached = usage.input_tokens.saturating_sub(usage.cache_read_tokens) as f64;
        let cache_read = usage.cache_read_tokens as f64;
        let cache_write = usage.cache_write_tokens as f64;
        let total = uncached * input
            + cache_read * m.cache_read_per_mtok.unwrap_or(input)
            + cache_write * m.cache_write_per_mtok.unwrap_or(input * 1.25)
            + usage.output_tokens as f64 * m.output_per_mtok;
        total / 1e6
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const MINIMAL: &str = r#"
id = "acme"
name = "Acme"
wire = "openai-chat"
base_url = "https://api.acme.test/"
auth = { kind = "bearer" }

[[models]]
id = "acme-large"
context = 1000
input_per_mtok = 2.0
output_per_mtok = 8.0
cache_read_per_mtok = 0.5
caps = ["tools"]
aliases = ["Acme-Large-2026"]

[[models]]
id = "acme-small"
context = 500
input_per_mtok = 1.0
output_per_mtok = 4.0
"#;

    fn acme() -> Provider {
        Registry::parse_provider("acme.toml", MINIMAL).expect("parse")
    }

    #[test]
    fn builtin_list_matches_providers_dir() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../providers");
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .expect("providers dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".toml"))
            .collect();
        on_disk.sort();
        let mut embedded: Vec<String> = BUILTIN_PROVIDER_FILES
            .iter()
            .map(|(n, _)| n.to_string())
            .collect();
        embedded.sort();
        assert_eq!(
            embedded, on_disk,
            "update BUILTIN_PROVIDER_FILES when adding provider files"
        );
    }

    #[test]
    fn every_builtin_file_parses_and_has_matching_id() {
        for (file, src) in BUILTIN_PROVIDER_FILES {
            let p = Registry::parse_provider(file, src).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert_eq!(format!("{}.toml", p.id), *file);
            assert!(!p.models.is_empty(), "{file} has no models");
            assert!(
                src.starts_with("# verified: "),
                "{file} must start with a `# verified:` comment"
            );
        }
        let reg = Registry::builtin();
        assert_eq!(reg.providers().count(), BUILTIN_PROVIDER_FILES.len());
    }

    #[test]
    fn builtin_provider_shapes() {
        let reg = Registry::builtin();
        let a = reg.get("anthropic").expect("anthropic");
        assert_eq!(a.kind, ProviderKind::Http);
        assert_eq!(a.wire, WireFormat::AnthropicMessages);
        assert_eq!(
            a.auth,
            AuthKind::Header {
                header: "x-api-key".into()
            }
        );
        assert_eq!(
            a.headers.get("anthropic-version").map(String::as_str),
            Some("2023-06-01")
        );
        let g = reg.get("gemini").expect("gemini");
        assert_eq!(g.wire, WireFormat::Gemini);
        let or = reg.get("openrouter").expect("openrouter");
        assert!(or.open_catalog);
        assert_eq!(or.base_url, "https://openrouter.ai/api");
        let o = reg.get("ollama").expect("ollama");
        assert_eq!(o.auth, AuthKind::None);
        assert_eq!(o.tier, "local");
        assert!(o.open_catalog);
        assert!(o
            .models
            .iter()
            .all(|m| m.input_per_mtok == 0.0 && m.output_per_mtok == 0.0));
        for p in reg.providers() {
            assert!(!p.base_url.ends_with('/'), "{}", p.id);
            assert!(
                !p.base_url.ends_with("/v1"),
                "{}: base_url must exclude the version path",
                p.id
            );
        }
    }

    #[test]
    fn builtin_bridges() {
        let reg = Registry::builtin();
        for (id, vendor) in [
            ("claude-cli", "claude"),
            ("codex-cli", "codex"),
            ("gemini-cli", "gemini"),
        ] {
            let p = reg.get(id).expect(id);
            assert!(p.is_bridge(), "{id}");
            assert_eq!(p.tier, "subscription");
            assert_eq!(p.auth, AuthKind::None);
            assert!(p.base_url.is_empty());
            assert!(p.model("default").is_some(), "{id}");
            assert_eq!(p.bridge.as_ref().map(|b| b.vendor.as_str()), Some(vendor));
            assert!(p.models.iter().all(|m| !m.has(Capability::Tools)));
        }
        assert!(!reg.get("anthropic").expect("anthropic").is_bridge());
    }

    #[test]
    fn bridge_validation() {
        let ok = r#"
id = "my-cli"
name = "Mine"
kind = "cli-bridge"
auth = { kind = "none" }
[bridge]
vendor = "claude"
command = "/opt/claude"
login = "claude login"
[[models]]
id = "default"
context = 1000
"#;
        let p = Registry::parse_provider("my.toml", ok).expect("valid bridge");
        assert!(p.is_bridge());
        let cases = [
            ok.replace("vendor = \"claude\"", "vendor = \"cursor\""),
            ok.replace("[bridge]\nvendor = \"claude\"\ncommand = \"/opt/claude\"\nlogin = \"claude login\"\n", ""),
            ok.replace("auth = { kind = \"none\" }", "auth = { kind = \"bearer\" }\nbase_url = \"https://x.test\""),
            ok.replace("context = 1000", "context = 1000\ninput_per_mtok = 1.0"),
            ok.replace("kind = \"cli-bridge\"", "base_url = \"https://x.test\""),
        ];
        for (i, src) in cases.iter().enumerate() {
            assert!(
                matches!(
                    Registry::parse_provider("my.toml", src),
                    Err(RegistryError::Invalid { .. })
                ),
                "case {i}"
            );
        }
    }

    #[test]
    fn parse_normalizes_base_url_and_defaults() {
        let p = acme();
        assert_eq!(p.base_url, "https://api.acme.test");
        assert_eq!(p.tier, "paid");
        assert!(!p.open_catalog);
        assert!(p.headers.is_empty());
    }

    #[test]
    fn parse_errors() {
        let bad_toml = Registry::parse_provider("x.toml", "id = ");
        assert!(matches!(bad_toml, Err(RegistryError::Parse { .. })));

        let cases: Vec<(&str, String)> = vec![
            (
                "bad id",
                MINIMAL.replace(r#"id = "acme""#, r#"id = "Acme_X""#),
            ),
            ("empty id", MINIMAL.replace(r#"id = "acme""#, r#"id = """#)),
            (
                "bad url",
                MINIMAL.replace("https://api.acme.test/", "ftp://acme"),
            ),
            (
                "zero context",
                MINIMAL.replace("context = 1000", "context = 0"),
            ),
            (
                "negative price",
                MINIMAL.replace("input_per_mtok = 2.0", "input_per_mtok = -1.0"),
            ),
            (
                "negative cache price",
                MINIMAL.replace("cache_read_per_mtok = 0.5", "cache_read_per_mtok = -0.5"),
            ),
            (
                "responses wire",
                MINIMAL.replace(r#"wire = "openai-chat""#, r#"wire = "openai-responses""#),
            ),
            (
                "dup model",
                MINIMAL.replace(r#"id = "acme-small""#, r#"id = "acme-large""#),
            ),
            (
                "dup alias",
                MINIMAL.replace(r#"id = "acme-small""#, r#"id = "acme-large-2026""#),
            ),
        ];
        for (name, src) in cases {
            let r = Registry::parse_provider("acme.toml", &src);
            assert!(
                matches!(r, Err(RegistryError::Invalid { .. })),
                "{name}: {r:?}"
            );
        }
        let err = Registry::parse_provider(
            "acme.toml",
            &MINIMAL.replace("context = 1000", "context = 0"),
        )
        .expect_err("invalid")
        .to_string();
        assert!(err.starts_with("acme.toml: invalid provider:"), "{err}");
    }

    #[test]
    fn model_lookup_by_id_and_alias_case_insensitive() {
        let p = acme();
        assert_eq!(
            p.model("acme-large").map(|m| m.id.as_str()),
            Some("acme-large")
        );
        assert_eq!(
            p.model("ACME-LARGE").map(|m| m.id.as_str()),
            Some("acme-large")
        );
        assert_eq!(
            p.model("acme-large-2026").map(|m| m.id.as_str()),
            Some("acme-large")
        );
        assert!(p.model("nope").is_none());
        assert!(p.model("acme-large").expect("m").has(Capability::Tools));
    }

    #[test]
    fn open_catalog_model_only_returns_listed() {
        let reg = Registry::builtin();
        let or = reg.get("openrouter").expect("openrouter");
        assert!(or.model("some-vendor/unlisted-model").is_none());
    }

    #[test]
    fn find_model_across_providers() {
        let mut reg = Registry::default();
        reg.insert(acme());
        let mut other = acme();
        other.id = "beta".into();
        reg.insert(other);
        let found: Vec<&str> = reg
            .find_model("Acme-Large-2026")
            .iter()
            .map(|(p, _)| p.id.as_str())
            .collect();
        assert_eq!(found, vec!["acme", "beta"]);
        assert!(reg.find_model("missing").is_empty());
    }

    #[test]
    fn cost_formula() {
        let mut reg = Registry::default();
        reg.insert(acme());
        let u = Usage {
            input_tokens: 1_000_000,
            output_tokens: 500_000,
            cache_read_tokens: 200_000,
            cache_write_tokens: 100_000,
        };
        // uncached 800k * 2 + cache_read 200k * 0.5 + cache_write 100k * (2 * 1.25) + out 500k * 8
        let expected =
            (800_000.0 * 2.0 + 200_000.0 * 0.5 + 100_000.0 * 2.5 + 500_000.0 * 8.0) / 1e6;
        assert!((reg.cost("acme", "acme-large", &u) - expected).abs() < 1e-9);
        // No cache prices → cache read at input price.
        let u2 = Usage {
            input_tokens: 1000,
            output_tokens: 0,
            cache_read_tokens: 400,
            cache_write_tokens: 0,
        };
        assert!((reg.cost("acme", "acme-small", &u2) - 1000.0 / 1e6).abs() < 1e-12);
        // Explicit cache write price wins.
        let mut p = acme();
        p.models[1].cache_write_per_mtok = Some(3.0);
        reg.insert(p);
        let u3 = Usage {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 1_000_000,
        };
        assert!((reg.cost("acme", "acme-small", &u3) - 3.0).abs() < 1e-12);
        // Alias lookup and unknowns.
        assert!(reg.cost("acme", "ACME-LARGE-2026", &u) > 0.0);
        assert_eq!(reg.cost("acme", "unknown", &u), 0.0);
        assert_eq!(reg.cost("nope", "acme-large", &u), 0.0);
        // cache_read > input saturates instead of underflowing.
        let u4 = Usage {
            input_tokens: 10,
            output_tokens: 0,
            cache_read_tokens: 20,
            cache_write_tokens: 0,
        };
        assert!((reg.cost("acme", "acme-large", &u4) - 20.0 * 0.5 / 1e6).abs() < 1e-15);
    }

    #[test]
    fn with_overrides_missing_dir_is_builtin() {
        let reg = Registry::with_overrides(Path::new("/definitely/not/here/9aihub")).expect("ok");
        assert_eq!(reg.providers().count(), BUILTIN_PROVIDER_FILES.len());
    }

    #[test]
    fn with_overrides_adds_and_replaces() {
        let dir = std::env::temp_dir().join(format!("hub-registry-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("acme.toml"), MINIMAL).expect("write");
        let ollama = r#"
id = "ollama"
name = "My Ollama"
wire = "openai-chat"
base_url = "http://10.0.0.5:11434"
auth = { kind = "none" }
tier = "local"
open_catalog = true
"#;
        std::fs::write(dir.join("ollama.toml"), ollama).expect("write");
        std::fs::write(dir.join("README.md"), "not a provider").expect("write");
        let reg = Registry::with_overrides(&dir).expect("ok");
        assert!(reg.get("acme").is_some());
        assert_eq!(
            reg.get("ollama").map(|p| p.base_url.as_str()),
            Some("http://10.0.0.5:11434")
        );
        assert_eq!(
            reg.get("ollama").map(|p| p.name.as_str()),
            Some("My Ollama")
        );
        assert!(reg.get("anthropic").is_some());

        std::fs::write(dir.join("broken.toml"), "id = \"BAD\"\nname=\"x\"\nwire=\"gemini\"\nbase_url=\"https://x\"\nauth={kind=\"none\"}\n")
            .expect("write");
        assert!(Registry::with_overrides(&dir).is_err());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
