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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub wire: WireFormat,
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
}

fn default_tier() -> String {
    "paid".into()
}

impl Provider {
    pub fn model(&self, id: &str) -> Option<&ModelInfo> {
        let _ = id;
        todo!("hub-registry: Provider::model (match id or alias)")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    providers: BTreeMap<String, Provider>,
}

impl Registry {
    /// Built-in providers embedded from `/providers/*.toml`.
    pub fn builtin() -> Self {
        todo!("hub-registry: Registry::builtin")
    }
    /// Built-ins plus user files from `dir` (same id overrides built-in).
    pub fn with_overrides(dir: &Path) -> Result<Self, RegistryError> {
        let _ = dir;
        todo!("hub-registry: Registry::with_overrides")
    }
    pub fn parse_provider(file: &str, toml_src: &str) -> Result<Provider, RegistryError> {
        let _ = (file, toml_src);
        todo!("hub-registry: Registry::parse_provider (parse + validate)")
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
        let _ = model_id;
        todo!("hub-registry: Registry::find_model")
    }
    /// Cost in USD for `usage` on provider/model. Unknown model → 0.0.
    pub fn cost(&self, provider: &str, model: &str, usage: &Usage) -> f64 {
        let _ = (provider, model, usage);
        todo!("hub-registry: Registry::cost")
    }
}
