//! `[catalog]`: the signed model & price catalog (ADR-013).

use serde::{Deserialize, Serialize};

/// Environment override for [`CatalogConfig::auto_update`] (`0`/`false` or `1`/`true`).
pub const CATALOG_AUTO_UPDATE_ENV: &str = "NINEAIHUB_CATALOG_AUTO_UPDATE";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogConfig {
    /// Check for a newer signed catalog once a day. On by default (opt-out).
    pub auto_update: bool,
    /// Where `catalog.json` is downloaded from (`<url>.sig` next to it). Default: the official
    /// catalog branch on GitHub.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Hex Ed25519 public key to trust instead of the one built into this binary
    /// (self-hosted or company catalogs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
}

impl Default for CatalogConfig {
    fn default() -> Self {
        Self {
            auto_update: true,
            url: None,
            public_key: None,
        }
    }
}

impl CatalogConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// `auto_update` after the [`CATALOG_AUTO_UPDATE_ENV`] override.
    pub fn auto_update_effective(&self) -> bool {
        match std::env::var(CATALOG_AUTO_UPDATE_ENV) {
            Ok(v) => parse_bool(&v).unwrap_or(self.auto_update),
            Err(_) => self.auto_update,
        }
    }

    /// Whether the environment pins `auto_update` (the dashboard shows it read-only then).
    pub fn auto_update_from_env() -> bool {
        std::env::var(CATALOG_AUTO_UPDATE_ENV)
            .ok()
            .and_then(|v| parse_bool(&v))
            .is_some()
    }

    /// Check `url` and `public_key` shapes. `http://` is allowed only for loopback hosts.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(u) = &self.url {
            if !url_allowed(u.trim()) {
                return Err(format!(
                    "catalog.url '{u}' must be an https:// URL (http:// only for localhost)"
                ));
            }
        }
        if let Some(k) = &self.public_key {
            let k = k.trim();
            if !k.is_empty() && (k.len() != 64 || !k.bytes().all(|b| b.is_ascii_hexdigit())) {
                return Err("catalog.public_key must be 64 hex characters".into());
            }
        }
        Ok(())
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// HTTPS with a host, or `http://` to a loopback host.
pub fn url_allowed(u: &str) -> bool {
    if u.chars().any(char::is_whitespace) {
        return false;
    }
    let (rest, https) = match u.strip_prefix("https://") {
        Some(r) => (r, true),
        None => match u.strip_prefix("http://") {
            Some(r) => (r, false),
            None => return false,
        },
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host_port.is_empty() || host_port.contains('@') {
        return false;
    }
    if https {
        return true;
    }
    let host = if let Some(h) = host_port.strip_prefix('[') {
        h.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_on_and_parses() {
        let c = CatalogConfig::default();
        assert!(c.auto_update && c.is_default());
        let c: CatalogConfig =
            toml::from_str("auto_update = false\nurl = \"https://mirror.corp.test/catalog.json\"")
                .unwrap();
        assert!(!c.auto_update);
        assert!(c.validate().is_ok());
    }

    #[test]
    fn url_and_key_rules() {
        let bad = |u: &str| {
            CatalogConfig {
                url: Some(u.into()),
                ..Default::default()
            }
            .validate()
            .is_err()
        };
        assert!(bad("http://example.com/catalog.json"));
        assert!(bad("ftp://x/y"));
        assert!(bad("https://user@x/y"));
        assert!(bad("https:///nohost"));
        assert!(!bad(
            "https://raw.githubusercontent.com/a/b/catalog/catalog.json"
        ));
        assert!(!bad("http://127.0.0.1:8080/catalog.json"));
        assert!(!bad("http://localhost/catalog.json"));
        let key = |k: &str| {
            CatalogConfig {
                public_key: Some(k.into()),
                ..Default::default()
            }
            .validate()
        };
        assert!(key("abc").is_err());
        assert!(key(&"ab".repeat(32)).is_ok());
        assert!(key("").is_ok());
    }
}
