//! `[decision]` settings: the decision router (ADR-017). Experimental, off by default.
//!
//! The decider's API key is never stored here; it lives in the secret store under
//! [`DECISION_KEY_ID`].

use serde::{Deserialize, Serialize};

/// Secret-store id of the decision model's API key.
pub const DECISION_KEY_ID: &str = "decision:api-key";

/// Shortest and longest allowed decision timeout, in milliseconds.
pub const DECISION_TIMEOUT_RANGE_MS: (u64, u64) = (50, 5_000);

/// Which decision service (and wire format) to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DecisionProvider {
    /// TypeSafe Jev, hosted (`POST https://api.typesafe.ai/v1/systemone`).
    Jev,
    /// Jev through OpenRouter's System One endpoint (`https://openrouter.ai/api/v1/systemone`).
    OpenrouterJev,
    /// Ollaya, a local server that speaks the same System One format (port 11435).
    #[default]
    Ollaya,
    /// Any OpenAI-compatible chat model (Ollama, LM Studio, a cloud API) prompted for JSON.
    OpenaiChat,
}

impl DecisionProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jev => "jev",
            Self::OpenrouterJev => "openrouter-jev",
            Self::Ollaya => "ollaya",
            Self::OpenaiChat => "openai-chat",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecisionConfig {
    /// Ask the decision model for `decision` combos. Off by default.
    pub enabled: bool,
    pub provider: DecisionProvider,
    /// Empty = the provider's default base URL.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub base_url: String,
    /// Empty = the provider's default model.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// Give up on the decider after this long and route hard-first.
    pub timeout_ms: u64,
    /// An `easy` verdict below this confidence keeps the hard targets first.
    pub min_confidence: f64,
    /// Longest excerpt of the latest user message sent to the decider, in characters.
    pub max_chars: usize,
    /// USD per 1M input tokens for the `openai-chat` adapter (cost tracking only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_per_mtok: Option<f64>,
    /// USD per 1M output tokens for the `openai-chat` adapter (cost tracking only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_per_mtok: Option<f64>,
}

impl Default for DecisionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: DecisionProvider::Ollaya,
            base_url: String::new(),
            model: String::new(),
            timeout_ms: 600,
            min_confidence: 0.7,
            max_chars: 1_500,
            input_per_mtok: None,
            output_per_mtok: None,
        }
    }
}

impl DecisionConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Normalise and check a config from the API or the file.
    pub fn validate(&mut self) -> Result<(), String> {
        self.base_url = self.base_url.trim().trim_end_matches('/').to_string();
        self.model = self.model.trim().to_string();
        if !self.base_url.is_empty()
            && !(self.base_url.starts_with("http://") || self.base_url.starts_with("https://"))
        {
            return Err("decision base_url must start with http:// or https://".into());
        }
        if self.model.chars().count() > 200 {
            return Err("decision model must be at most 200 characters".into());
        }
        let (lo, hi) = DECISION_TIMEOUT_RANGE_MS;
        if !(lo..=hi).contains(&self.timeout_ms) {
            return Err(format!("decision timeout_ms must be {lo}-{hi}"));
        }
        if !(0.0..=1.0).contains(&self.min_confidence) {
            return Err("decision min_confidence must be between 0 and 1".into());
        }
        if !(100..=20_000).contains(&self.max_chars) {
            return Err("decision max_chars must be 100-20000".into());
        }
        for p in [self.input_per_mtok, self.output_per_mtok]
            .into_iter()
            .flatten()
        {
            if !(p.is_finite() && p >= 0.0) {
                return Err("decision prices must be non-negative numbers".into());
            }
        }
        Ok(())
    }

    /// Timeout clamped to the allowed range (a hand-edited file may hold anything).
    pub fn timeout(&self) -> std::time::Duration {
        let (lo, hi) = DECISION_TIMEOUT_RANGE_MS;
        std::time::Duration::from_millis(self.timeout_ms.clamp(lo, hi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_toml_and_defaults() {
        let c: DecisionConfig = toml::from_str("").unwrap();
        assert_eq!(c, DecisionConfig::default());
        assert!(!c.enabled);
        let c: DecisionConfig = toml::from_str(
            r#"
            enabled = true
            provider = "openrouter-jev"
            model = "typesafe/jev-1.14"
            timeout_ms = 400
            min_confidence = 0.8
            "#,
        )
        .unwrap();
        assert!(c.enabled);
        assert_eq!(c.provider, DecisionProvider::OpenrouterJev);
        assert_eq!(c.timeout().as_millis(), 400);
        assert!(toml::from_str::<DecisionConfig>("provider = \"nope\"").is_err());
    }

    #[test]
    fn config_file_section() {
        let c = crate::Config::parse("[decision]\nenabled = true\nprovider = \"jev\"\n").unwrap();
        assert!(c.decision.enabled);
        assert_eq!(c.decision.provider, DecisionProvider::Jev);
        assert_eq!(c.decision.timeout_ms, 600);
        let c = crate::Config::parse("").unwrap();
        assert!(c.decision.is_default());
        // An untouched section is not written back.
        assert!(!toml::to_string(&c).unwrap().contains("[decision]"));
    }

    #[test]
    fn validates() {
        let mut c = DecisionConfig {
            base_url: " http://127.0.0.1:11435/ ".into(),
            ..Default::default()
        };
        c.validate().unwrap();
        assert_eq!(c.base_url, "http://127.0.0.1:11435");
        for bad in [
            DecisionConfig {
                base_url: "ftp://x".into(),
                ..Default::default()
            },
            DecisionConfig {
                timeout_ms: 10,
                ..Default::default()
            },
            DecisionConfig {
                min_confidence: 1.5,
                ..Default::default()
            },
            DecisionConfig {
                input_per_mtok: Some(-1.0),
                ..Default::default()
            },
        ] {
            let mut b = bad;
            assert!(b.validate().is_err(), "{b:?}");
        }
        let wild = DecisionConfig {
            timeout_ms: 999_999,
            ..Default::default()
        };
        assert_eq!(wild.timeout().as_millis(), 5_000);
    }
}
