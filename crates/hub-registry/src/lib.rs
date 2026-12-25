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

pub mod catalog;
pub mod radar;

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
    /// Thinking blocks are bound to the exact conversation they were written in
    /// (Anthropic's history-editing check, ADR-018): any change to `system`, `tools` or
    /// an earlier message makes the API reject the request. The hub then skips answer
    /// rewrites that the client would send back as history (tool-call recovery).
    /// A plain field, not a [`Capability`], so older binaries reading a newer
    /// catalog ignore it instead of rejecting the provider.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub history_immutable: bool,
}

/// An official free tier (`[free_tier]` in a provider file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FreeTier {
    /// Whether the provider currently offers a free tier. Default `true`.
    #[serde(default = "default_true")]
    pub available: bool,
    /// One line on the limits, e.g. "30 RPM, 14,400 req/day".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Official page that documents the free tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
    /// Listed model ids usable at no cost on the free tier. Only these are used by the
    /// `hub/free` profile and costed at $0 there. Empty = a trial credit or free quota
    /// that is not tied to specific models.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// Account-wide free requests per day, when the provider documents one number for the
    /// whole account. Seeds the suggested manual quota limit (ADR-011).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests_per_day: Option<u64>,
    /// Account-wide free tokens per day (same rules as `requests_per_day`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_day: Option<u64>,
}

fn default_true() -> bool {
    true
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
    /// URL where users create an account (shown in the UI's free-tier section).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signup_url: Option<String>,
    /// Endpoint path appended to `base_url` instead of the wire's default
    /// (`/v1/chat/completions`, `/v1/messages`). Must start with `/`. Not allowed for
    /// the `gemini` wire, whose path depends on the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// "subscription" | "paid" | "cheap" | "free" | "local" — default tier hint for profiles.
    #[serde(default = "default_tier")]
    pub tier: String,
    /// Allow routing to model ids not listed in `models` (e.g. OpenRouter, Ollama).
    #[serde(default)]
    pub open_catalog: bool,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
    /// Official free tier, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_tier: Option<FreeTier>,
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

    /// Whether `model` (id or alias) is listed in this provider's available free tier.
    pub fn is_free_tier_model(&self, model: &str) -> bool {
        let Some(ft) = self.free_tier.as_ref().filter(|f| f.available) else {
            return false;
        };
        let Some(m) = self.model(model) else {
            return false;
        };
        ft.models.iter().any(|f| f.eq_ignore_ascii_case(&m.id))
    }

    /// Whether the provider offers an official free tier.
    pub fn has_free_tier(&self) -> bool {
        self.free_tier.as_ref().is_some_and(|f| f.available)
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
        "abacus.toml",
        include_str!("../../../providers/abacus.toml"),
    ),
    ("ai21.toml", include_str!("../../../providers/ai21.toml")),
    (
        "aimlapi.toml",
        include_str!("../../../providers/aimlapi.toml"),
    ),
    (
        "amazon-nova.toml",
        include_str!("../../../providers/amazon-nova.toml"),
    ),
    (
        "anthropic.toml",
        include_str!("../../../providers/anthropic.toml"),
    ),
    ("arcee.toml", include_str!("../../../providers/arcee.toml")),
    (
        "azure-openai.toml",
        include_str!("../../../providers/azure-openai.toml"),
    ),
    (
        "baseten.toml",
        include_str!("../../../providers/baseten.toml"),
    ),
    (
        "bedrock.toml",
        include_str!("../../../providers/bedrock.toml"),
    ),
    (
        "berget.toml",
        include_str!("../../../providers/berget.toml"),
    ),
    (
        "byteplus.toml",
        include_str!("../../../providers/byteplus.toml"),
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
        "cloudferro.toml",
        include_str!("../../../providers/cloudferro.toml"),
    ),
    (
        "cloudflare-workers-ai.toml",
        include_str!("../../../providers/cloudflare-workers-ai.toml"),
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
        "cortecs.toml",
        include_str!("../../../providers/cortecs.toml"),
    ),
    (
        "crusoe.toml",
        include_str!("../../../providers/crusoe.toml"),
    ),
    (
        "dashscope-cn.toml",
        include_str!("../../../providers/dashscope-cn.toml"),
    ),
    (
        "dashscope.toml",
        include_str!("../../../providers/dashscope.toml"),
    ),
    (
        "deepinfra.toml",
        include_str!("../../../providers/deepinfra.toml"),
    ),
    (
        "deepseek.toml",
        include_str!("../../../providers/deepseek.toml"),
    ),
    (
        "digitalocean.toml",
        include_str!("../../../providers/digitalocean.toml"),
    ),
    (
        "docker-model-runner.toml",
        include_str!("../../../providers/docker-model-runner.toml"),
    ),
    (
        "doubleword.toml",
        include_str!("../../../providers/doubleword.toml"),
    ),
    ("evroc.toml", include_str!("../../../providers/evroc.toml")),
    ("exo.toml", include_str!("../../../providers/exo.toml")),
    (
        "featherless.toml",
        include_str!("../../../providers/featherless.toml"),
    ),
    (
        "fireworks.toml",
        include_str!("../../../providers/fireworks.toml"),
    ),
    (
        "friendli.toml",
        include_str!("../../../providers/friendli.toml"),
    ),
    (
        "gemini-cli.toml",
        include_str!("../../../providers/gemini-cli.toml"),
    ),
    (
        "gemini.toml",
        include_str!("../../../providers/gemini.toml"),
    ),
    (
        "gmicloud.toml",
        include_str!("../../../providers/gmicloud.toml"),
    ),
    (
        "gpt4all.toml",
        include_str!("../../../providers/gpt4all.toml"),
    ),
    ("groq.toml", include_str!("../../../providers/groq.toml")),
    (
        "hetzner.toml",
        include_str!("../../../providers/hetzner.toml"),
    ),
    (
        "huawei-maas.toml",
        include_str!("../../../providers/huawei-maas.toml"),
    ),
    (
        "huggingface.toml",
        include_str!("../../../providers/huggingface.toml"),
    ),
    (
        "hyperbolic.toml",
        include_str!("../../../providers/hyperbolic.toml"),
    ),
    (
        "inception.toml",
        include_str!("../../../providers/inception.toml"),
    ),
    (
        "infomaniak.toml",
        include_str!("../../../providers/infomaniak.toml"),
    ),
    ("jan.toml", include_str!("../../../providers/jan.toml")),
    ("kilo.toml", include_str!("../../../providers/kilo.toml")),
    (
        "koboldcpp.toml",
        include_str!("../../../providers/koboldcpp.toml"),
    ),
    (
        "lemonade.toml",
        include_str!("../../../providers/lemonade.toml"),
    ),
    (
        "litellm.toml",
        include_str!("../../../providers/litellm.toml"),
    ),
    (
        "llama-swap.toml",
        include_str!("../../../providers/llama-swap.toml"),
    ),
    (
        "llamacpp.toml",
        include_str!("../../../providers/llamacpp.toml"),
    ),
    (
        "llamafile.toml",
        include_str!("../../../providers/llamafile.toml"),
    ),
    (
        "llmgateway.toml",
        include_str!("../../../providers/llmgateway.toml"),
    ),
    (
        "lmdeploy.toml",
        include_str!("../../../providers/lmdeploy.toml"),
    ),
    (
        "lmstudio.toml",
        include_str!("../../../providers/lmstudio.toml"),
    ),
    (
        "localai.toml",
        include_str!("../../../providers/localai.toml"),
    ),
    (
        "longcat.toml",
        include_str!("../../../providers/longcat.toml"),
    ),
    ("meta.toml", include_str!("../../../providers/meta.toml")),
    (
        "minimax-cn.toml",
        include_str!("../../../providers/minimax-cn.toml"),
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
        "mistralrs.toml",
        include_str!("../../../providers/mistralrs.toml"),
    ),
    (
        "mlx-lm.toml",
        include_str!("../../../providers/mlx-lm.toml"),
    ),
    (
        "modelscope.toml",
        include_str!("../../../providers/modelscope.toml"),
    ),
    (
        "moonshot-cn.toml",
        include_str!("../../../providers/moonshot-cn.toml"),
    ),
    (
        "moonshot.toml",
        include_str!("../../../providers/moonshot.toml"),
    ),
    ("morph.toml", include_str!("../../../providers/morph.toml")),
    (
        "nearai.toml",
        include_str!("../../../providers/nearai.toml"),
    ),
    (
        "nebius.toml",
        include_str!("../../../providers/nebius.toml"),
    ),
    (
        "novita.toml",
        include_str!("../../../providers/novita.toml"),
    ),
    (
        "nvidia.toml",
        include_str!("../../../providers/nvidia.toml"),
    ),
    ("oci.toml", include_str!("../../../providers/oci.toml")),
    (
        "ollama-cloud.toml",
        include_str!("../../../providers/ollama-cloud.toml"),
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
        "opencode.toml",
        include_str!("../../../providers/opencode.toml"),
    ),
    (
        "openrouter.toml",
        include_str!("../../../providers/openrouter.toml"),
    ),
    (
        "ovhcloud.toml",
        include_str!("../../../providers/ovhcloud.toml"),
    ),
    (
        "parasail.toml",
        include_str!("../../../providers/parasail.toml"),
    ),
    ("phala.toml", include_str!("../../../providers/phala.toml")),
    ("poe.toml", include_str!("../../../providers/poe.toml")),
    (
        "poolside.toml",
        include_str!("../../../providers/poolside.toml"),
    ),
    (
        "prime-intellect.toml",
        include_str!("../../../providers/prime-intellect.toml"),
    ),
    (
        "qianfan.toml",
        include_str!("../../../providers/qianfan.toml"),
    ),
    ("qiniu.toml", include_str!("../../../providers/qiniu.toml")),
    (
        "ramalama.toml",
        include_str!("../../../providers/ramalama.toml"),
    ),
    (
        "reflection.toml",
        include_str!("../../../providers/reflection.toml"),
    ),
    (
        "regolo.toml",
        include_str!("../../../providers/regolo.toml"),
    ),
    (
        "requesty.toml",
        include_str!("../../../providers/requesty.toml"),
    ),
    (
        "sakana.toml",
        include_str!("../../../providers/sakana.toml"),
    ),
    (
        "sambanova.toml",
        include_str!("../../../providers/sambanova.toml"),
    ),
    (
        "sarvam.toml",
        include_str!("../../../providers/sarvam.toml"),
    ),
    (
        "scaleway.toml",
        include_str!("../../../providers/scaleway.toml"),
    ),
    (
        "sensenova.toml",
        include_str!("../../../providers/sensenova.toml"),
    ),
    (
        "sglang.toml",
        include_str!("../../../providers/sglang.toml"),
    ),
    (
        "siliconflow-cn.toml",
        include_str!("../../../providers/siliconflow-cn.toml"),
    ),
    (
        "siliconflow.toml",
        include_str!("../../../providers/siliconflow.toml"),
    ),
    (
        "snowflake-cortex.toml",
        include_str!("../../../providers/snowflake-cortex.toml"),
    ),
    (
        "stackit.toml",
        include_str!("../../../providers/stackit.toml"),
    ),
    (
        "stepfun.toml",
        include_str!("../../../providers/stepfun.toml"),
    ),
    (
        "synthetic.toml",
        include_str!("../../../providers/synthetic.toml"),
    ),
    (
        "tabbyapi.toml",
        include_str!("../../../providers/tabbyapi.toml"),
    ),
    (
        "tencent-tokenhub.toml",
        include_str!("../../../providers/tencent-tokenhub.toml"),
    ),
    (
        "tenstorrent.toml",
        include_str!("../../../providers/tenstorrent.toml"),
    ),
    (
        "textgen-webui.toml",
        include_str!("../../../providers/textgen-webui.toml"),
    ),
    ("tgi.toml", include_str!("../../../providers/tgi.toml")),
    (
        "tinfoil.toml",
        include_str!("../../../providers/tinfoil.toml"),
    ),
    (
        "tinker.toml",
        include_str!("../../../providers/tinker.toml"),
    ),
    (
        "together.toml",
        include_str!("../../../providers/together.toml"),
    ),
    (
        "upstage.toml",
        include_str!("../../../providers/upstage.toml"),
    ),
    (
        "venice.toml",
        include_str!("../../../providers/venice.toml"),
    ),
    (
        "vercel.toml",
        include_str!("../../../providers/vercel.toml"),
    ),
    ("vllm.toml", include_str!("../../../providers/vllm.toml")),
    (
        "volcengine.toml",
        include_str!("../../../providers/volcengine.toml"),
    ),
    ("vultr.toml", include_str!("../../../providers/vultr.toml")),
    ("wandb.toml", include_str!("../../../providers/wandb.toml")),
    (
        "writer.toml",
        include_str!("../../../providers/writer.toml"),
    ),
    ("xai.toml", include_str!("../../../providers/xai.toml")),
    (
        "xiaomi.toml",
        include_str!("../../../providers/xiaomi.toml"),
    ),
    (
        "xinference.toml",
        include_str!("../../../providers/xinference.toml"),
    ),
    ("zai.toml", include_str!("../../../providers/zai.toml")),
    ("zhipu.toml", include_str!("../../../providers/zhipu.toml")),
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

fn valid_http_url(u: &str) -> bool {
    let rest = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"));
    match rest {
        Some(r) => {
            let host = r.split(['/', '?', '#']).next().unwrap_or("");
            !host.is_empty() && !u.chars().any(char::is_whitespace)
        }
        None => false,
    }
}

fn check_url(file: &str, field: &str, v: &Option<String>) -> Result<(), RegistryError> {
    match v {
        Some(u) if !valid_http_url(u.trim()) => Err(invalid(
            file,
            format!("{field} '{u}' must be an http:// or https:// URL with a host"),
        )),
        _ => Ok(()),
    }
}

fn validate_path(file: &str, p: &mut Provider) -> Result<(), RegistryError> {
    let Some(path) = p.path.as_mut() else {
        return Ok(());
    };
    let trimmed = path.trim().to_string();
    if p.wire == WireFormat::Gemini {
        return Err(invalid(
            file,
            "path is not supported for wire 'gemini' (its path depends on the model)",
        ));
    }
    if !trimmed.starts_with('/')
        || trimmed.len() < 2
        || trimmed.contains("://")
        || trimmed.contains("//")
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c == '?' || c == '#')
    {
        return Err(invalid(
            file,
            format!(
                "path '{path}' must start with '/' and contain no scheme, query, fragment or spaces"
            ),
        ));
    }
    *path = trimmed;
    Ok(())
}

fn validate_free_tier(file: &str, p: &mut Provider) -> Result<(), RegistryError> {
    let Some(ft) = &p.free_tier else {
        return Ok(());
    };
    if let Some(n) = &ft.notes {
        if n.trim().is_empty() || n.contains('\n') || n.contains('\r') {
            return Err(invalid(
                file,
                "free_tier.notes must be a single non-empty line",
            ));
        }
    }
    check_url(file, "free_tier.docs_url", &ft.docs_url)?;
    if !ft.available && !ft.models.is_empty() {
        return Err(invalid(
            file,
            "free_tier.models must be empty when free_tier.available = false",
        ));
    }
    let mut seen: Vec<String> = Vec::new();
    for id in &ft.models {
        let Some(m) = p.model(id) else {
            return Err(invalid(
                file,
                format!("free_tier.models: '{id}' is not a listed model"),
            ));
        };
        let key = m.id.to_ascii_lowercase();
        if seen.contains(&key) {
            return Err(invalid(file, format!("free_tier.models: duplicate '{id}'")));
        }
        seen.push(key);
    }
    // Store canonical model ids so lookups by id or alias both match.
    let canonical: Vec<String> = ft
        .models
        .iter()
        .filter_map(|id| p.model(id).map(|m| m.id.clone()))
        .collect();
    if let Some(ft) = p.free_tier.as_mut() {
        ft.models = canonical;
    }
    Ok(())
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

fn validate_models(file: &str, p: &mut Provider) -> Result<(), RegistryError> {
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
    check_url(file, "signup_url", &p.signup_url)?;
    validate_path(file, p)?;
    validate_free_tier(file, p)?;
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
        reg.apply_user_dir(dir)?;
        Ok(reg)
    }

    /// Insert every `*.toml` provider file of `dir` (file-name order; same id replaces).
    /// A missing `dir` is not an error.
    pub fn apply_user_dir(&mut self, dir: &Path) -> Result<(), RegistryError> {
        if !dir.exists() {
            return Ok(());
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
            self.insert(p);
        }
        Ok(())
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

    /// Whether `model` is in `provider`'s free tier (see [`Provider::is_free_tier_model`]).
    pub fn is_free_tier_model(&self, provider: &str, model: &str) -> bool {
        self.get(provider)
            .is_some_and(|p| p.is_free_tier_model(model))
    }

    /// Like [`Registry::cost`], but a free-tier model used on the free tier costs $0.
    ///
    /// `on_free_tier` is the caller's statement that the key in use is a free-tier key
    /// (the server passes `true` for requests routed through the `hub/free` profile).
    /// The same model id is often billed on a paid key (Gemini, Groq, Cerebras), so a
    /// free-tier model reached any other way keeps its listed price.
    pub fn cost_on_tier(
        &self,
        provider: &str,
        model: &str,
        usage: &Usage,
        on_free_tier: bool,
    ) -> f64 {
        if on_free_tier && self.is_free_tier_model(provider, model) {
            return 0.0;
        }
        self.cost(provider, model, usage)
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
            // Local servers (LM Studio, vLLM, ...) may list no models: ids depend on what
            // the user loads, so they rely on the open catalog.
            let local_open = p.tier == "local" && p.open_catalog;
            // Deployment-specific endpoints (Azure OpenAI) route by deployment name: the base URL
            // carries a `YOUR-` placeholder and no model ids can be listed.
            let per_deployment = p.open_catalog && p.base_url.contains("YOUR-");
            assert!(
                local_open || per_deployment || !p.models.is_empty(),
                "{file} has no models"
            );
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
    fn builtin_ids_unique_and_urls_valid() {
        let reg = Registry::builtin();
        assert!(
            BUILTIN_PROVIDER_FILES.len() >= 100,
            "expected 100+ built-in providers"
        );
        let mut ids: Vec<&str> = Vec::new();
        for p in reg.providers() {
            assert!(!ids.contains(&p.id.as_str()), "duplicate id {}", p.id);
            ids.push(&p.id);
            assert!(
                p.is_bridge() || valid_http_url(&p.base_url),
                "{}: base_url",
                p.id
            );
            for (field, u) in [
                ("docs", &p.docs),
                ("key_url", &p.key_url),
                ("signup_url", &p.signup_url),
            ] {
                if let Some(u) = u {
                    assert!(u.starts_with("https://"), "{}: {field} {u}", p.id);
                    assert!(valid_http_url(u), "{}: {field} {u}", p.id);
                }
            }
            if p.tier == "local" {
                assert_eq!(p.auth, AuthKind::None, "{}", p.id);
                assert!(
                    p.base_url.starts_with("http://127.0.0.1:"),
                    "{}: local servers bind to loopback",
                    p.id
                );
                assert!(p.free_tier.is_none(), "{}: local is already free", p.id);
            } else if !p.is_bridge() {
                assert!(p.base_url.starts_with("https://"), "{}", p.id);
            }
        }
        assert_eq!(ids.len(), BUILTIN_PROVIDER_FILES.len());
    }

    #[test]
    fn builtin_free_tiers_and_paths() {
        let reg = Registry::builtin();
        for p in reg.providers() {
            if let Some(ft) = &p.free_tier {
                assert!(ft.available, "{}", p.id);
                let notes = ft.notes.as_deref().unwrap_or("");
                assert!(!notes.is_empty() && notes.len() <= 140, "{}: notes", p.id);
                let docs = ft.docs_url.as_deref().unwrap_or("");
                assert!(docs.starts_with("https://"), "{}: docs_url", p.id);
                assert!(
                    p.signup_url.is_some(),
                    "{}: free tier needs signup_url",
                    p.id
                );
                for m in &ft.models {
                    assert!(p.is_free_tier_model(m), "{}: {m}", p.id);
                }
            }
            if let Some(path) = &p.path {
                assert!(path.starts_with('/'), "{}", p.id);
                assert_ne!(p.wire, WireFormat::Gemini, "{}", p.id);
            }
        }
        let with_models: Vec<&str> = reg
            .providers()
            .filter(|p| p.free_tier.as_ref().is_some_and(|f| !f.models.is_empty()))
            .map(|p| p.id.as_str())
            .collect();
        for id in [
            "cerebras",
            "cohere",
            "gemini",
            "groq",
            "nvidia",
            "openrouter",
            "requesty",
            "sambanova",
        ] {
            assert!(with_models.contains(&id), "{id} should list free models");
        }
        assert!(reg.is_free_tier_model("openrouter", "z-ai/glm-5.3:free"));
        assert!(!reg.is_free_tier_model("openrouter", "anthropic/claude-opus-5.5"));
        assert!(!reg.is_free_tier_model("anthropic", "claude-opus-5-5"));
        let di = reg.get("deepinfra").expect("deepinfra");
        assert_eq!(di.path.as_deref(), Some("/chat/completions"));
        assert_eq!(di.base_url, "https://api.deepinfra.com/v1/openai");
    }

    #[test]
    fn path_and_free_tier_parse_and_validate() {
        let src = MINIMAL.replace(
            "auth = { kind = \"bearer\" }",
            "auth = { kind = \"bearer\" }\npath = \" /chat/completions \"\nsignup_url = \"https://acme.test/join\"\n\n[free_tier]\nnotes = \"10 RPM\"\ndocs_url = \"https://acme.test/free\"\nmodels = [\"Acme-Large-2026\"]",
        );
        let p = Registry::parse_provider("acme.toml", &src).expect("parse");
        assert_eq!(p.path.as_deref(), Some("/chat/completions"));
        assert_eq!(p.signup_url.as_deref(), Some("https://acme.test/join"));
        let ft = p.free_tier.as_ref().expect("free tier");
        assert!(ft.available, "available defaults to true");
        assert!(p.has_free_tier());
        // Aliases resolve to the listed model.
        assert!(p.is_free_tier_model("acme-large"));
        assert!(p.is_free_tier_model("ACME-LARGE-2026"));
        assert!(!p.is_free_tier_model("acme-small"));
        assert!(!p.is_free_tier_model("unknown"));
        // Existing files without the new fields still parse unchanged.
        let plain = acme();
        assert!(plain.path.is_none() && plain.free_tier.is_none() && plain.signup_url.is_none());
        assert!(!plain.has_free_tier());

        let with = |extra: &str| {
            MINIMAL.replace(
                "auth = { kind = \"bearer\" }",
                &format!("auth = {{ kind = \"bearer\" }}\n{extra}"),
            )
        };
        let bad: Vec<(&str, String)> = vec![
            ("relative path", with("path = \"chat/completions\"")),
            ("slash only", with("path = \"/\"")),
            ("path with query", with("path = \"/chat?x=1\"")),
            ("path with scheme", with("path = \"/https://x/y\"")),
            ("path with space", with("path = \"/chat completions\"")),
            (
                "gemini path",
                with("path = \"/x\"").replace("openai-chat", "gemini"),
            ),
            ("bad signup", with("signup_url = \"acme.test\"")),
            (
                "unknown free model",
                with("[free_tier]\nnotes = \"x\"\nmodels = [\"nope\"]"),
            ),
            (
                "dup free model",
                with("[free_tier]\nmodels = [\"acme-large\", \"Acme-Large-2026\"]"),
            ),
            ("multi-line notes", with("[free_tier]\nnotes = \"a\\nb\"")),
            ("blank notes", with("[free_tier]\nnotes = \"  \"")),
            ("bad docs_url", with("[free_tier]\ndocs_url = \"ftp://x\"")),
            (
                "unavailable with models",
                with("[free_tier]\navailable = false\nmodels = [\"acme-large\"]"),
            ),
        ];
        for (name, src) in bad {
            let r = Registry::parse_provider("acme.toml", &src);
            assert!(
                matches!(r, Err(RegistryError::Invalid { .. })),
                "{name}: {r:?}"
            );
        }
    }

    #[test]
    fn free_tier_models_cost_zero_on_free_tier() {
        let mut reg = Registry::default();
        let src = MINIMAL.replace(
            "auth = { kind = \"bearer\" }",
            "auth = { kind = \"bearer\" }\n\n[free_tier]\nnotes = \"x\"\nmodels = [\"acme-large\"]",
        );
        reg.insert(Registry::parse_provider("acme.toml", &src).expect("parse"));
        let u = Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        };
        // On the free tier a listed free model costs nothing...
        assert_eq!(reg.cost_on_tier("acme", "acme-large", &u, true), 0.0);
        assert_eq!(reg.cost_on_tier("acme", "acme-large-2026", &u, true), 0.0);
        // ...a paid key is still billed at list price...
        assert!((reg.cost_on_tier("acme", "acme-large", &u, false) - 10.0).abs() < 1e-9);
        // ...and a model outside the free tier is billed either way.
        assert!((reg.cost_on_tier("acme", "acme-small", &u, true) - 5.0).abs() < 1e-9);

        // Built-ins: free-only models are $0 whatever the route; key-level free tiers
        // are $0 only on the free tier.
        let reg = Registry::builtin();
        for (prov, model) in [
            ("openrouter", "z-ai/glm-5.3:free"),
            ("nvidia", "moonshotai/kimi-k3"),
            ("cohere", "command-a-plus-05-2026"),
            ("requesty", "google/gemma-4-31b-it"),
            ("sambanova", "gpt-oss-120b"),
        ] {
            assert_eq!(reg.cost(prov, model, &u), 0.0, "{prov}/{model}");
            assert_eq!(reg.cost_on_tier(prov, model, &u, true), 0.0);
        }
        assert!(reg.cost("gemini", "gemini-3.8-flash", &u) > 0.0);
        assert_eq!(
            reg.cost_on_tier("gemini", "gemini-3.8-flash", &u, true),
            0.0
        );
        assert_eq!(
            reg.cost_on_tier("groq", "openai/gpt-oss-120b", &u, true),
            0.0
        );
        assert!(reg.cost_on_tier("groq", "openai/gpt-oss-120b", &u, false) > 0.0);
        // Not a free-tier model: billed even when routed through hub/free.
        assert!(reg.cost_on_tier("gemini", "gemini-4-carbon", &u, true) > 0.0);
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
