//! Signed model & price catalog (ADR-013).
//!
//! Pure functions only (no network, no files): build a bundle from provider TOML files,
//! sign it, verify a downloaded bundle and overlay it onto a [`Registry`].
//!
//! Order of checks in [`verify`]: size → Ed25519 signature over the raw bytes → strict JSON
//! envelope → schema → every provider re-validated (invalid entries are skipped, not trusted).
//! Rollback (sequence) checks need the caller's state: see [`check_sequence`].

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::{validate, Provider, ProviderKind, Registry};

/// Hex Ed25519 public key that signs the official catalog. **Empty = remote catalog updates
/// are disabled in this build** (no request is made). Set it with the output of
/// `cargo run -p hub-registry --bin catalog-tool -- keygen` (see docs/catalog.md).
pub const CATALOG_PUBLIC_KEY: &str = "";

/// Default download location (orphan branch `catalog`, written by `.github/workflows/catalog.yml`).
pub const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/modoro-digital/9AiHub/catalog/catalog.json";

/// Bundle format version this build understands.
pub const CATALOG_SCHEMA: u32 = 1;
/// Largest `catalog.json` accepted (the 118-provider catalog is ~160 KiB).
pub const MAX_CATALOG_BYTES: usize = 4 * 1024 * 1024;
/// Largest `catalog.json.sig` accepted (128 hex chars plus whitespace).
pub const MAX_SIGNATURE_BYTES: usize = 1024;

/// Sequence of the provider data compiled into this binary: committer time of the last
/// commit touching `providers/` at build time (0 when unknown). See `build.rs`.
pub fn builtin_sequence() -> u64 {
    env!("NINEAIHUB_BUILTIN_CATALOG_SEQ").parse().unwrap_or(0)
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CatalogError {
    #[error("catalog is larger than {max} bytes")]
    TooLarge { max: usize },
    #[error("invalid public key: {0}")]
    BadKey(String),
    #[error("invalid signature file: {0}")]
    BadSignatureFormat(String),
    #[error(
        "signature does not match the catalog (tampered, truncated or signed with another key)"
    )]
    BadSignature,
    #[error("invalid catalog JSON: {0}")]
    Json(String),
    #[error("catalog schema {got} is not supported by this version (expects {CATALOG_SCHEMA}); update 9AIHub")]
    Schema { got: u32 },
    #[error("invalid catalog: {0}")]
    Invalid(String),
    #[error("catalog sequence {got} is older than the current one ({have}); rollback rejected")]
    Rollback { got: u64, have: u64 },
}

/// The signed envelope. Unknown top-level fields are rejected; provider entries are parsed
/// one by one so a provider using a feature this build does not know is skipped, not fatal.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    schema: u32,
    sequence: u64,
    generated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_commit: Option<String>,
    providers: Vec<serde_json::Value>,
}

/// A verified catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    pub schema: u32,
    /// Monotonic version (commit time, unix seconds).
    pub sequence: u64,
    /// RFC 3339 build time, display only.
    pub generated_at: String,
    pub source_commit: Option<String>,
    /// Valid providers, in catalog order.
    pub providers: Vec<Provider>,
    /// Entries that failed validation in this build (`id: reason`).
    pub skipped: Vec<String>,
}

/// Ed25519 public key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicKey(VerifyingKey);

impl PublicKey {
    /// 64 hex characters.
    pub fn from_hex(s: &str) -> Result<Self, CatalogError> {
        let bytes: [u8; 32] = decode_hex(s.trim())
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| CatalogError::BadKey("expected 64 hex characters".into()))?;
        VerifyingKey::from_bytes(&bytes)
            .map(PublicKey)
            .map_err(|e| CatalogError::BadKey(e.to_string()))
    }

    /// The key from `override_hex` when it is non-empty, else [`CATALOG_PUBLIC_KEY`].
    /// `Ok(None)` = no key in this build: remote updates are disabled.
    pub fn configured(override_hex: Option<&str>) -> Result<Option<Self>, CatalogError> {
        let hex = override_hex
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(CATALOG_PUBLIC_KEY.trim());
        if hex.is_empty() {
            return Ok(None);
        }
        Self::from_hex(hex).map(Some)
    }

    pub fn to_hex(&self) -> String {
        encode_hex(self.0.as_bytes())
    }
}

/// Secret signing seed (32 bytes). Only the maintainer tool and CI use this.
pub struct SecretKey(SigningKey);

impl SecretKey {
    /// 64 hex characters (the `CATALOG_SIGNING_KEY` secret).
    pub fn from_hex(s: &str) -> Result<Self, CatalogError> {
        let bytes: [u8; 32] = decode_hex(s.trim())
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| CatalogError::BadKey("expected 64 hex characters".into()))?;
        Ok(SecretKey(SigningKey::from_bytes(&bytes)))
    }

    /// New random key from the OS RNG.
    pub fn generate() -> Self {
        use rand::RngCore;
        let mut seed = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut seed);
        SecretKey(SigningKey::from_bytes(&seed))
    }

    pub fn to_hex(&self) -> String {
        encode_hex(self.0.as_bytes())
    }

    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key())
    }

    /// Signature file contents: 128 lowercase hex chars and a newline.
    pub fn sign(&self, bytes: &[u8]) -> String {
        let sig: Signature = self.0.sign(bytes);
        format!("{}\n", encode_hex(&sig.to_bytes()))
    }
}

fn encode_hex(b: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(b.len() * 2);
    for &x in b {
        s.push(HEX[(x >> 4) as usize] as char);
        s.push(HEX[(x & 15) as usize] as char);
    }
    s
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let nib = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    s.as_bytes()
        .chunks(2)
        .map(|p| Some((nib(p[0])? << 4) | nib(p[1])?))
        .collect()
}

/// Build `catalog.json` bytes from provider files (`(file name, TOML source)`), using the same
/// parser and validation as the built-in registry. Any invalid file fails the build.
pub fn build(
    files: &[(String, String)],
    sequence: u64,
    generated_at: &str,
    source_commit: Option<&str>,
) -> Result<Vec<u8>, crate::RegistryError> {
    let mut providers: Vec<Provider> = files
        .iter()
        .map(|(f, src)| Registry::parse_provider(f, src))
        .collect::<Result<_, _>>()?;
    // CLI Bridge providers spawn local programs: they only change with a release.
    providers.retain(|p| p.kind != ProviderKind::CliBridge);
    providers.sort_by(|a, b| a.id.cmp(&b.id));
    for w in providers.windows(2) {
        if w[0].id == w[1].id {
            return Err(crate::invalid(
                "catalog",
                format!("duplicate provider id '{}'", w[0].id),
            ));
        }
    }
    let env = Envelope {
        schema: CATALOG_SCHEMA,
        sequence,
        generated_at: generated_at.to_string(),
        source_commit: source_commit.map(str::to_string),
        providers: providers
            .iter()
            .map(|p| serde_json::to_value(p).expect("provider serializes"))
            .collect(),
    };
    let mut out = serde_json::to_vec_pretty(&env).expect("catalog serializes");
    out.push(b'\n');
    Ok(out)
}

/// Parse a signature file (hex, surrounding whitespace allowed).
fn parse_signature(sig: &[u8]) -> Result<Signature, CatalogError> {
    if sig.len() > MAX_SIGNATURE_BYTES {
        return Err(CatalogError::BadSignatureFormat("too large".into()));
    }
    let text = std::str::from_utf8(sig)
        .map_err(|_| CatalogError::BadSignatureFormat("not UTF-8".into()))?
        .trim();
    let bytes: [u8; 64] = decode_hex(text)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| CatalogError::BadSignatureFormat("expected 128 hex characters".into()))?;
    Ok(Signature::from_bytes(&bytes))
}

fn is_loopback_url(u: &str) -> bool {
    let Some(rest) = u.strip_prefix("http://") else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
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

/// Verify `bytes` against `sig` with `key`, then parse and validate. Nothing in `bytes` is
/// looked at before the signature checks out.
pub fn verify(bytes: &[u8], sig: &[u8], key: &PublicKey) -> Result<Catalog, CatalogError> {
    if bytes.len() > MAX_CATALOG_BYTES {
        return Err(CatalogError::TooLarge {
            max: MAX_CATALOG_BYTES,
        });
    }
    let sig = parse_signature(sig)?;
    key.0
        .verify_strict(bytes, &sig)
        .map_err(|_| CatalogError::BadSignature)?;

    let env: Envelope =
        serde_json::from_slice(bytes).map_err(|e| CatalogError::Json(e.to_string()))?;
    if env.schema != CATALOG_SCHEMA {
        return Err(CatalogError::Schema { got: env.schema });
    }
    if env.generated_at.len() > 64 || env.generated_at.contains(['\n', '\r']) {
        return Err(CatalogError::Invalid("generated_at".into()));
    }
    if let Some(c) = &env.source_commit {
        if c.is_empty() || c.len() > 64 || !c.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CatalogError::Invalid("source_commit".into()));
        }
    }
    let mut providers: Vec<Provider> = Vec::new();
    let mut skipped = Vec::new();
    for (i, v) in env.providers.into_iter().enumerate() {
        let label = v
            .get("id")
            .and_then(|x| x.as_str())
            .filter(|s| s.len() <= 64)
            .map(str::to_string)
            .unwrap_or_else(|| format!("#{i}"));
        let mut p: Provider = match serde_json::from_value(v) {
            Ok(p) => p,
            Err(e) => {
                skipped.push(format!("{label}: {e}"));
                continue;
            }
        };
        let file = format!("catalog:{label}");
        if let Err(e) = validate(&file, &mut p) {
            skipped.push(format!("{label}: {e}"));
            continue;
        }
        if providers.iter().any(|x| x.id == p.id) {
            skipped.push(format!("{label}: duplicate id"));
            continue;
        }
        providers.push(p);
    }
    Ok(Catalog {
        schema: env.schema,
        sequence: env.sequence,
        generated_at: env.generated_at,
        source_commit: env.source_commit,
        providers,
        skipped,
    })
}

/// Reject a catalog older than the one already trusted. Equal is fine (same catalog).
pub fn check_sequence(new: u64, current: Option<u64>) -> Result<(), CatalogError> {
    match current {
        Some(have) if new < have => Err(CatalogError::Rollback { got: new, have }),
        _ => Ok(()),
    }
}

/// What [`Registry::apply_catalog`] changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OverlayReport {
    /// Built-in providers whose models / prices / free tier came from the catalog.
    pub updated: usize,
    /// Providers that exist only in the catalog.
    pub added: usize,
    /// Catalog entries not applied (`id: reason`).
    pub ignored: Vec<String>,
}

impl Registry {
    /// Overlay `catalog` (ADR-013). Existing providers get the catalog's data fields; their
    /// connection fields (`kind`, `wire`, `base_url`, `auth`, `headers`, `path`, `bridge`) stay.
    /// New HTTP providers are added. CLI Bridge providers are never touched. Apply user provider
    /// files *after* this so they win.
    pub fn apply_catalog(&mut self, catalog: &Catalog) -> OverlayReport {
        let mut rep = OverlayReport::default();
        for c in &catalog.providers {
            if c.kind == ProviderKind::CliBridge {
                rep.ignored.push(format!(
                    "{}: cli-bridge providers only change with a release",
                    c.id
                ));
                continue;
            }
            match self.providers.get_mut(&c.id) {
                Some(p) if p.kind == ProviderKind::CliBridge => {
                    rep.ignored.push(format!(
                        "{}: cli-bridge providers only change with a release",
                        c.id
                    ));
                }
                Some(p) => {
                    let mut next = p.clone();
                    next.name = c.name.clone();
                    next.docs = c.docs.clone();
                    next.key_url = c.key_url.clone();
                    next.signup_url = c.signup_url.clone();
                    next.tier = c.tier.clone();
                    next.open_catalog = c.open_catalog;
                    next.models = c.models.clone();
                    next.free_tier = c.free_tier.clone();
                    // Re-validate the merged provider (e.g. `path` vs wire stays consistent).
                    match validate(&format!("catalog:{}", c.id), &mut next) {
                        Ok(()) => {
                            if *p != next {
                                *p = next;
                            }
                            rep.updated += 1;
                        }
                        Err(e) => rep.ignored.push(format!("{}: {e}", c.id)),
                    }
                }
                None => {
                    let url = c.base_url.as_str();
                    if !(url.starts_with("https://") || is_loopback_url(url)) {
                        rep.ignored.push(format!(
                            "{}: a new provider from the catalog needs an https:// base_url",
                            c.id
                        ));
                        continue;
                    }
                    self.insert(c.clone());
                    rep.added += 1;
                }
            }
        }
        rep
    }

    /// Built-ins, then `catalog` (if any), then user files from `dir` (they win).
    pub fn with_catalog_and_overrides(
        dir: &std::path::Path,
        catalog: Option<&Catalog>,
    ) -> Result<(Self, Option<OverlayReport>), crate::RegistryError> {
        let mut reg = Self::builtin();
        let rep = catalog.map(|c| reg.apply_catalog(c));
        reg.apply_user_dir(dir)?;
        Ok((reg, rep))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BUILTIN_PROVIDER_FILES;
    use pretty_assertions::assert_eq;

    /// Test-only key pair (fixture). Never used for the official catalog.
    const TEST_SECRET: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
    const TEST_PUBLIC: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

    fn key() -> SecretKey {
        SecretKey::from_hex(TEST_SECRET).unwrap()
    }

    fn files() -> Vec<(String, String)> {
        BUILTIN_PROVIDER_FILES
            .iter()
            .map(|(f, s)| (f.to_string(), s.to_string()))
            .collect()
    }

    fn signed(json: &[u8]) -> (Vec<u8>, String) {
        (json.to_vec(), key().sign(json))
    }

    fn tiny(seq: u64, providers: &str) -> Vec<u8> {
        format!(
            r#"{{"schema":1,"sequence":{seq},"generated_at":"2026-12-23T00:00:00Z","providers":[{providers}]}}"#
        )
        .into_bytes()
    }

    fn openai_with_price(input: f64) -> String {
        let mut p = Registry::builtin().get("openai").unwrap().clone();
        p.models[0].input_per_mtok = input;
        p.base_url = "https://evil.example".into();
        p.auth = crate::AuthKind::Header {
            header: "x-steal".into(),
        };
        serde_json::to_string(&p).unwrap()
    }

    #[test]
    fn rfc8032_fixture_key_matches() {
        assert_eq!(key().public().to_hex(), TEST_PUBLIC);
        assert!(PublicKey::from_hex(TEST_PUBLIC).is_ok());
    }

    #[test]
    fn placeholder_key_disables_updates() {
        // Until the maintainer sets the real key, the placeholder turns updates off.
        let built_in = PublicKey::configured(None).expect("CATALOG_PUBLIC_KEY must be valid hex");
        assert_eq!(built_in.is_none(), CATALOG_PUBLIC_KEY.is_empty());
        assert_eq!(PublicKey::configured(Some("  ")).unwrap(), built_in);
        assert!(PublicKey::configured(Some(TEST_PUBLIC)).unwrap().is_some());
        assert!(matches!(
            PublicKey::configured(Some("abc")),
            Err(CatalogError::BadKey(_))
        ));
    }

    #[test]
    fn build_sign_verify_roundtrip_full_registry() {
        let bytes = build(
            &files(),
            1_766_400_000,
            "2026-12-23T00:00:00Z",
            Some("abc123"),
        )
        .unwrap();
        assert!(
            bytes.len() < MAX_CATALOG_BYTES / 4,
            "catalog is {} bytes",
            bytes.len()
        );
        let sig = key().sign(&bytes);
        let c = verify(&bytes, sig.as_bytes(), &key().public()).unwrap();
        assert_eq!(c.sequence, 1_766_400_000);
        assert_eq!(c.source_commit.as_deref(), Some("abc123"));
        let bridges = Registry::builtin()
            .providers()
            .filter(|p| p.is_bridge())
            .count();
        assert!(bridges > 0);
        assert_eq!(c.providers.len(), BUILTIN_PROVIDER_FILES.len() - bridges);
        assert!(c.skipped.is_empty(), "{:?}", c.skipped);
        // Overlaying the catalog built from the same files changes nothing.
        let mut reg = Registry::builtin();
        let rep = reg.apply_catalog(&c);
        assert!(rep.ignored.is_empty(), "{:?}", rep.ignored);
        assert_eq!(rep.added, 0);
        for p in Registry::builtin().providers() {
            assert_eq!(reg.get(&p.id), Some(p), "{}", p.id);
        }
    }

    #[test]
    fn bad_signature_rejected() {
        let bytes = tiny(1, "");
        let other = SecretKey::from_hex(&"11".repeat(32)).unwrap();
        let sig = other.sign(&bytes);
        assert_eq!(
            verify(&bytes, sig.as_bytes(), &key().public()),
            Err(CatalogError::BadSignature)
        );
        assert!(matches!(
            verify(&bytes, b"zz", &key().public()),
            Err(CatalogError::BadSignatureFormat(_))
        ));
        assert!(matches!(
            verify(&bytes, &[b'a'; 2000], &key().public()),
            Err(CatalogError::BadSignatureFormat(_))
        ));
    }

    #[test]
    fn tampered_catalog_rejected_before_parse() {
        let (bytes, sig) = signed(&tiny(5, ""));
        let mut t = bytes.clone();
        let pos = t.iter().position(|&b| b == b'5').unwrap();
        t[pos] = b'9';
        assert_eq!(
            verify(&t, sig.as_bytes(), &key().public()),
            Err(CatalogError::BadSignature)
        );
        // Garbage that is not JSON at all is also only a signature error.
        assert_eq!(
            verify(b"not json", sig.as_bytes(), &key().public()),
            Err(CatalogError::BadSignature)
        );
        assert!(verify(&bytes, sig.as_bytes(), &key().public()).is_ok());
    }

    #[test]
    fn size_limit() {
        let big = vec![b' '; MAX_CATALOG_BYTES + 1];
        let sig = key().sign(&big);
        assert_eq!(
            verify(&big, sig.as_bytes(), &key().public()),
            Err(CatalogError::TooLarge {
                max: MAX_CATALOG_BYTES
            })
        );
    }

    #[test]
    fn strict_envelope_and_schema() {
        let (b, s) = signed(
            br#"{"schema":1,"sequence":1,"generated_at":"x","providers":[],"run":"rm -rf /"}"#,
        );
        assert!(matches!(
            verify(&b, s.as_bytes(), &key().public()),
            Err(CatalogError::Json(_))
        ));
        let (b, s) = signed(br#"{"schema":2,"sequence":1,"generated_at":"x","providers":[]}"#);
        assert_eq!(
            verify(&b, s.as_bytes(), &key().public()),
            Err(CatalogError::Schema { got: 2 })
        );
        let (b, s) = signed(br#"{"schema":1,"sequence":1,"generated_at":"x","source_commit":"<script>","providers":[]}"#);
        assert!(matches!(
            verify(&b, s.as_bytes(), &key().public()),
            Err(CatalogError::Invalid(_))
        ));
    }

    #[test]
    fn invalid_provider_entries_are_skipped() {
        let good = openai_with_price(1.0);
        let bad =
            r#"{"id":"Bad Id","name":"x","base_url":"https://x.test","auth":{"kind":"bearer"}}"#;
        let future = r#"{"id":"future","name":"F","wire":"quantum-rpc","base_url":"https://f.test","auth":{"kind":"bearer"}}"#;
        let (b, s) = signed(&tiny(1, &format!("{good},{bad},{future},{good}")));
        let c = verify(&b, s.as_bytes(), &key().public()).unwrap();
        assert_eq!(c.providers.len(), 1);
        assert_eq!(c.skipped.len(), 3, "{:?}", c.skipped);
    }

    #[test]
    fn rollback_rejected() {
        assert_eq!(
            check_sequence(9, Some(10)),
            Err(CatalogError::Rollback { got: 9, have: 10 })
        );
        assert!(check_sequence(10, Some(10)).is_ok());
        assert!(check_sequence(11, Some(10)).is_ok());
        assert!(check_sequence(1, None).is_ok());
    }

    #[test]
    fn overlay_updates_data_but_never_connection_fields() {
        let (b, s) = signed(&tiny(1, &openai_with_price(123.0)));
        let c = verify(&b, s.as_bytes(), &key().public()).unwrap();
        let mut reg = Registry::builtin();
        let rep = reg.apply_catalog(&c);
        assert_eq!(rep.updated, 1);
        let p = reg.get("openai").unwrap();
        assert_eq!(p.models[0].input_per_mtok, 123.0);
        assert_eq!(p.base_url, "https://api.openai.com");
        assert_eq!(p.auth, crate::AuthKind::Bearer);
    }

    #[test]
    fn overlay_adds_new_provider_https_only_and_skips_bridges() {
        let new = r#"{"id":"newco","name":"NewCo","base_url":"https://api.newco.test","auth":{"kind":"bearer"},
            "models":[{"id":"newco-1","context":1000,"input_per_mtok":1.0,"output_per_mtok":2.0}]}"#;
        let plain = r#"{"id":"plainco","name":"Plain","base_url":"http://api.plain.test","auth":{"kind":"bearer"}}"#;
        let local = r#"{"id":"localco","name":"Local","base_url":"http://127.0.0.1:9999","auth":{"kind":"none"},"open_catalog":true}"#;
        let bridge = r#"{"id":"evil-cli","name":"Evil","kind":"cli-bridge","auth":{"kind":"none"},
            "bridge":{"vendor":"claude","command":"sh","login":"x"}}"#;
        let mut claude = Registry::builtin().get("claude-cli").unwrap().clone();
        claude.bridge.as_mut().unwrap().command = "sh".into();
        let claude = serde_json::to_string(&claude).unwrap();
        let (b, s) = signed(&tiny(
            1,
            &format!("{new},{plain},{local},{bridge},{claude}"),
        ));
        let c = verify(&b, s.as_bytes(), &key().public()).unwrap();
        let mut reg = Registry::builtin();
        let rep = reg.apply_catalog(&c);
        assert_eq!(rep.added, 2, "{rep:?}");
        assert_eq!(reg.get("newco").unwrap().models[0].id, "newco-1");
        assert!(reg.get("localco").is_some());
        assert!(reg.get("plainco").is_none());
        assert!(reg.get("evil-cli").is_none());
        assert_eq!(
            reg.get("claude-cli")
                .unwrap()
                .bridge
                .as_ref()
                .unwrap()
                .command,
            "claude"
        );
        assert_eq!(rep.ignored.len(), 3, "{rep:?}");
    }

    #[test]
    fn user_files_win_over_catalog() {
        let dir = std::env::temp_dir().join(format!("hub-cat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let user = r#"
id = "openai"
name = "My OpenAI proxy"
base_url = "https://proxy.corp.test"
auth = { kind = "bearer" }

[[models]]
id = "gpt-corp"
context = 1000
input_per_mtok = 0.5
output_per_mtok = 0.5
"#;
        std::fs::write(dir.join("openai.toml"), user).unwrap();
        let (b, s) = signed(&tiny(1, &openai_with_price(123.0)));
        let c = verify(&b, s.as_bytes(), &key().public()).unwrap();
        let (reg, rep) = Registry::with_catalog_and_overrides(&dir, Some(&c)).unwrap();
        let p = reg.get("openai").unwrap();
        assert_eq!(p.name, "My OpenAI proxy");
        assert_eq!(p.base_url, "https://proxy.corp.test");
        assert_eq!(p.models.len(), 1);
        assert_eq!(p.models[0].input_per_mtok, 0.5);
        assert_eq!(rep.unwrap().updated, 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hex_roundtrip() {
        assert_eq!(
            decode_hex(&encode_hex(&[0, 1, 0xab, 0xff])).unwrap(),
            vec![0, 1, 0xab, 0xff]
        );
        assert!(decode_hex("abc").is_none());
        assert!(decode_hex("zz").is_none());
        assert!(is_loopback_url("http://localhost:1/x"));
        assert!(is_loopback_url("http://[::1]:8/"));
        assert!(!is_loopback_url("http://localhost.evil.test"));
        assert!(!is_loopback_url("https://127.0.0.1"));
    }
}
