//! Server mode settings (ADR-010): run the hub on a VPS behind a reverse proxy.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::{Result, StoreError};

/// `1`/`true` turns server mode on for this run.
pub const SERVER_ENV: &str = "NINEAIHUB_SERVER";
/// Public URL of the hub in server mode, e.g. `https://hub.example.com`.
pub const PUBLIC_URL_ENV: &str = "NINEAIHUB_PUBLIC_URL";
/// Comma-separated IPs/CIDRs of reverse proxies whose `X-Forwarded-For` is trusted.
pub const TRUSTED_PROXIES_ENV: &str = "NINEAIHUB_TRUSTED_PROXIES";
/// `1`/`true` keeps trial-only providers (NVIDIA NIM, Cohere) in `hub/free` (ADR-014).
pub const FREE_INCLUDE_TRIAL_ENV: &str = "NINEAIHUB_FREE_INCLUDE_TRIAL";

/// `[server]` in `config.toml`. Off by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ServerConfig {
    /// Treat every HTTP request as public and turn off local-only features.
    pub enabled: bool,
    /// The URL people use, e.g. `https://hub.example.com`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_url: Option<String>,
    /// Reverse proxies (IPs or CIDRs) allowed to report the client IP in
    /// `X-Forwarded-For`. Loopback is always trusted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trusted_proxies: Vec<String>,
    /// Keep trial-only providers (NVIDIA API Catalog, Cohere trial keys) in the built-in
    /// `hub/free` profile on a shared server (ADR-014). Off by default: their trial terms
    /// cover the key owner's own testing/evaluation, not a company-wide production hub.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub free_include_trial_providers: bool,
}

fn truthy(v: &str) -> bool {
    matches!(
        v.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

impl ServerConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Apply [`SERVER_ENV`], [`PUBLIC_URL_ENV`] and [`TRUSTED_PROXIES_ENV`].
    pub fn with_env(self) -> Self {
        self.with_vars(|k| std::env::var(k).ok())
    }

    /// [`ServerConfig::with_env`] with an injectable lookup (tests).
    pub fn with_vars(mut self, get: impl Fn(&str) -> Option<String>) -> Self {
        if let Some(v) = get(SERVER_ENV).filter(|v| !v.trim().is_empty()) {
            self.enabled = truthy(&v);
        }
        if let Some(v) = get(PUBLIC_URL_ENV).filter(|v| !v.trim().is_empty()) {
            self.public_url = Some(v.trim().to_string());
        }
        if let Some(v) = get(FREE_INCLUDE_TRIAL_ENV).filter(|v| !v.trim().is_empty()) {
            self.free_include_trial_providers = truthy(&v);
        }
        if let Some(v) = get(TRUSTED_PROXIES_ENV).filter(|v| !v.trim().is_empty()) {
            self.trusted_proxies = v
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
        }
        self
    }

    /// Validate an enabled server config. `Ok(None)` when server mode is off.
    pub fn resolve(&self) -> Result<Option<ServerMode>> {
        if !self.enabled {
            return Ok(None);
        }
        let url = self.public_url.as_deref().unwrap_or("").trim();
        if url.is_empty() {
            return Err(StoreError::Config(format!(
                "server mode needs the public URL people use, e.g. --public-url \
                 https://hub.example.com (or {PUBLIC_URL_ENV}, or [server] public_url)"
            )));
        }
        let (public_url, host, https) = parse_public_url(url)?;
        let trusted_proxies = self
            .trusted_proxies
            .iter()
            .map(|s| TrustedProxy::parse(s))
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(ServerMode {
            public_url,
            host,
            https,
            trusted_proxies,
            free_include_trial_providers: self.free_include_trial_providers,
        }))
    }
}

/// `https://Hub.Example.com/` → (`https://hub.example.com`, `hub.example.com`, true).
fn parse_public_url(url: &str) -> Result<(String, String, bool)> {
    let bad = |why: &str| {
        StoreError::Config(format!(
            "invalid public URL '{url}': {why} (expected e.g. https://hub.example.com)"
        ))
    };
    let (scheme, rest) = url.split_once("://").ok_or_else(|| bad("no scheme"))?;
    let https = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(bad("use https://")),
    };
    let rest = rest.trim_end_matches('/');
    if rest.contains(['/', '?', '#']) {
        return Err(bad("serve the hub at the root of its host name (no path)"));
    }
    if rest.contains('@') {
        return Err(bad("no user info"));
    }
    let host = crate::normalize_host(rest);
    if host.is_empty() {
        return Err(bad("no host name"));
    }
    let loopback = host == "localhost"
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    if !https && !loopback {
        return Err(bad(
            "must be https:// (sign-in cookies are Secure); plain http:// only for localhost",
        ));
    }
    Ok((
        format!(
            "{}://{}",
            if https { "https" } else { "http" },
            rest.to_ascii_lowercase()
        ),
        host,
        https,
    ))
}

/// Validated server mode settings for one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerMode {
    /// `https://hub.example.com` (no trailing slash).
    pub public_url: String,
    /// `hub.example.com`: always passes the Host allowlist.
    pub host: String,
    /// Browsers reach the hub over TLS (cookies get `Secure` + `__Host-`).
    pub https: bool,
    /// Proxies whose forwarding headers are trusted for the client IP.
    pub trusted_proxies: Vec<TrustedProxy>,
    /// `[server] free_include_trial_providers` (ADR-014).
    pub free_include_trial_providers: bool,
}

impl ServerMode {
    /// Loopback or one of [`ServerMode::trusted_proxies`].
    pub fn is_trusted_proxy(&self, ip: IpAddr) -> bool {
        is_loopback(ip) || self.trusted_proxies.iter().any(|p| p.contains(ip))
    }
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// An IP or CIDR (`10.0.0.0/8`, `fd00::/8`, `172.30.0.2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedProxy {
    net: IpAddr,
    prefix: u8,
}

impl TrustedProxy {
    pub fn parse(s: &str) -> Result<Self> {
        let bad = || StoreError::Config(format!("invalid trusted proxy '{s}' (IP or CIDR)"));
        let s = s.trim();
        let (ip, prefix) = match s.split_once('/') {
            Some((ip, p)) => (ip, Some(p.parse::<u8>().map_err(|_| bad())?)),
            None => (s, None),
        };
        let net: IpAddr = ip
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse()
            .map_err(|_| bad())?;
        let max = if net.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        if prefix > max {
            return Err(bad());
        }
        Ok(Self { net, prefix })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        // Compare IPv4-mapped IPv6 peers as IPv4.
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        };
        match (self.net, ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let mask = if self.prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - u32::from(self.prefix))
                };
                u32::from(n) & mask == u32::from(a) & mask
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let mask = if self.prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - u32::from(self.prefix))
                };
                u128::from(n) & mask == u128::from(a) & mask
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn parses_from_toml_and_env() {
        let cfg = crate::Config::parse(
            "[server]\nenabled = true\npublic_url = \"https://Hub.Example.com/\"\n\
             trusted_proxies = [\"172.30.0.0/24\"]\n",
        )
        .unwrap();
        assert!(cfg.server.enabled);
        let m = cfg.server.resolve().unwrap().unwrap();
        assert_eq!(m.public_url, "https://hub.example.com");
        assert_eq!(m.host, "hub.example.com");
        assert!(m.https);
        assert!(m.is_trusted_proxy("172.30.0.7".parse().unwrap()));
        assert!(m.is_trusted_proxy("127.0.0.1".parse().unwrap()));
        assert!(!m.is_trusted_proxy("172.30.1.7".parse().unwrap()));

        // Default: off, and not written back to config.toml.
        let d = crate::Config::default();
        assert!(d.server.resolve().unwrap().is_none());
        assert!(!toml::to_string(&d).unwrap().contains("[server]"));

        // Env overrides the file.
        let s = ServerConfig::default().with_vars(vars(&[
            (SERVER_ENV, "1"),
            (PUBLIC_URL_ENV, "https://ai.corp.example"),
            (TRUSTED_PROXIES_ENV, "10.0.0.1, fd00::/8"),
        ]));
        let m = s.resolve().unwrap().unwrap();
        assert_eq!(m.host, "ai.corp.example");
        assert!(m.is_trusted_proxy("10.0.0.1".parse().unwrap()));
        assert!(!m.is_trusted_proxy("10.0.0.2".parse().unwrap()));
        assert!(m.is_trusted_proxy("fd00::5".parse().unwrap()));
        let off = cfg.server.clone().with_vars(vars(&[(SERVER_ENV, "0")]));
        assert!(off.resolve().unwrap().is_none());
    }

    #[test]
    fn free_include_trial_providers_from_file_and_env() {
        let c: ServerConfig = toml::from_str("enabled = true\npublic_url = \"https://h.example.com\"\nfree_include_trial_providers = true").unwrap();
        assert!(c.free_include_trial_providers);
        assert!(c.resolve().unwrap().unwrap().free_include_trial_providers);
        let d = ServerConfig::default();
        assert!(!d.free_include_trial_providers);
        let e = d.with_vars(|k| (k == FREE_INCLUDE_TRIAL_ENV).then(|| "1".to_string()));
        assert!(e.free_include_trial_providers);
        // Not written back when off.
        let out = toml::to_string(&ServerConfig::default()).unwrap();
        assert!(!out.contains("free_include"));
    }

    #[test]
    fn rejects_unsafe_public_urls() {
        let on = |u: &str| ServerConfig {
            enabled: true,
            public_url: Some(u.into()),
            trusted_proxies: vec![],
            ..Default::default()
        };
        assert!(ServerConfig {
            enabled: true,
            ..Default::default()
        }
        .resolve()
        .is_err());
        for bad in [
            "http://hub.example.com",
            "hub.example.com",
            "ftp://hub.example.com",
            "https://hub.example.com/sub",
            "https://user@hub.example.com",
            "https://",
        ] {
            assert!(on(bad).resolve().is_err(), "{bad}");
        }
        assert!(
            !on("http://localhost:8080")
                .resolve()
                .unwrap()
                .unwrap()
                .https
        );
        let bad_proxy = ServerConfig {
            trusted_proxies: vec!["10.0.0.0/33".into()],
            ..on("https://hub.example.com")
        };
        assert!(bad_proxy.resolve().is_err());
        assert!(TrustedProxy::parse("nope").is_err());
        assert!(TrustedProxy::parse("0.0.0.0/0")
            .unwrap()
            .contains("8.8.8.8".parse().unwrap()));
        assert!(TrustedProxy::parse("10.1.0.0/16")
            .unwrap()
            .contains("::ffff:10.1.2.3".parse().unwrap()));
    }
}
