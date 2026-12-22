//! Encrypted `secrets.json` (ADR-010 §6): XChaCha20-Poly1305 with a 32-byte key
//! from `NINEAIHUB_SECRETS_KEY` or `NINEAIHUB_SECRETS_KEY_FILE`.
//!
//! Each entry is sealed separately with a random 192-bit nonce and the secret id
//! as associated data, so ciphertexts cannot be moved between ids. A sealed
//! "check" value detects a wrong key before anything is overwritten.

use std::collections::BTreeMap;
use std::path::Path;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::{Result, StoreError};

/// Environment variable holding the key (64 hex chars or base64 of 32 bytes).
pub const SECRETS_KEY_ENV: &str = "NINEAIHUB_SECRETS_KEY";
/// Environment variable naming a file that holds the key (same encodings).
pub const SECRETS_KEY_FILE_ENV: &str = "NINEAIHUB_SECRETS_KEY_FILE";
/// `format` value of an encrypted secrets file.
pub const SEALED_FORMAT: &str = "9aihub-secrets/xchacha20poly1305/v1";

const CHECK_AAD: &[u8] = b"9aihub:check";
const CHECK_PLAIN: &[u8] = b"9aihub-secrets-key-ok";
const NONCE_LEN: usize = 24;

/// A 32-byte secrets key. Never printed (no `Debug` of the bytes).
#[derive(Clone)]
pub struct SecretsKey([u8; 32]);

impl std::fmt::Debug for SecretsKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretsKey(..)")
    }
}

impl Drop for SecretsKey {
    fn drop(&mut self) {
        self.0 = [0; 32];
    }
}

fn key_err(msg: impl Into<String>) -> StoreError {
    StoreError::Secret(msg.into())
}

impl SecretsKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Parse 64 hex characters or standard base64 of exactly 32 bytes
    /// (`openssl rand -hex 32` / `openssl rand -base64 32`).
    pub fn parse(text: &str) -> Result<Self> {
        let t = text.trim();
        if t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut out = [0u8; 32];
            for (i, chunk) in t.as_bytes().chunks(2).enumerate() {
                let s = std::str::from_utf8(chunk).map_err(|_| key_err("invalid hex"))?;
                out[i] = u8::from_str_radix(s, 16).map_err(|_| key_err("invalid hex"))?;
            }
            return Ok(Self(out));
        }
        match B64.decode(t) {
            Ok(v) if v.len() == 32 => {
                let mut out = [0u8; 32];
                out.copy_from_slice(&v);
                Ok(Self(out))
            }
            _ => Err(key_err(format!(
                "the secrets key must be 32 random bytes as 64 hex characters or base64 \
                 (create one with `openssl rand -hex 32`); see {SECRETS_KEY_ENV}"
            ))),
        }
    }

    /// Fresh random key.
    pub fn generate() -> Self {
        let mut k = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut k);
        Self(k)
    }

    /// Hex encoding (for `9aihub secrets-key generate`).
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Key from [`SECRETS_KEY_ENV`] / [`SECRETS_KEY_FILE_ENV`], if either is set.
    pub fn from_env() -> Result<Option<Self>> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    pub(crate) fn from_vars(get: impl Fn(&str) -> Option<String>) -> Result<Option<Self>> {
        let inline = get(SECRETS_KEY_ENV).filter(|v| !v.trim().is_empty());
        let file = get(SECRETS_KEY_FILE_ENV).filter(|v| !v.trim().is_empty());
        match (inline, file) {
            (Some(_), Some(_)) => Err(key_err(format!(
                "set only one of {SECRETS_KEY_ENV} and {SECRETS_KEY_FILE_ENV}"
            ))),
            (Some(v), None) => Self::parse(&v).map(Some),
            (None, Some(path)) => {
                let text = std::fs::read_to_string(path.trim()).map_err(|e| {
                    key_err(format!(
                        "cannot read {SECRETS_KEY_FILE_ENV} ({}): {e}",
                        path.trim()
                    ))
                })?;
                Self::parse(&text).map(Some)
            }
            (None, None) => Ok(None),
        }
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(&self.0))
    }

    fn seal(&self, plain: &[u8], aad: &[u8]) -> Result<String> {
        let mut nonce = [0u8; NONCE_LEN];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let ct = self
            .cipher()
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad })
            .map_err(|_| key_err("encryption failed"))?;
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        Ok(B64.encode(out))
    }

    fn open(&self, sealed: &str, aad: &[u8]) -> Option<Vec<u8>> {
        let raw = B64.decode(sealed.trim()).ok()?;
        if raw.len() <= NONCE_LEN {
            return None;
        }
        let (nonce, ct) = raw.split_at(NONCE_LEN);
        self.cipher()
            .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad })
            .ok()
    }
}

fn entry_aad(id: &str) -> Vec<u8> {
    let mut v = b"9aihub:secret:".to_vec();
    v.extend_from_slice(id.as_bytes());
    v
}

#[derive(Serialize, Deserialize)]
struct SealedFile {
    format: String,
    check: String,
    #[serde(default)]
    entries: BTreeMap<String, String>,
}

/// Whether `bytes` is an encrypted secrets file.
pub(crate) fn is_sealed(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Probe {
        format: Option<serde_json::Value>,
    }
    serde_json::from_slice::<Probe>(bytes)
        .ok()
        .and_then(|p| p.format)
        .and_then(|f| f.as_str().map(|s| s.starts_with("9aihub-secrets/")))
        .unwrap_or(false)
}

/// Read and decrypt `path`. A plaintext file (older versions) is returned as
/// is; it gets encrypted on the next write.
pub(crate) fn read(path: &Path, key: &SecretsKey) -> Result<BTreeMap<String, String>> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e.into()),
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(BTreeMap::new());
    }
    if !is_sealed(&bytes) {
        return serde_json::from_slice(&bytes)
            .map_err(|e| key_err(format!("{}: invalid JSON ({e})", path.display())));
    }
    let file: SealedFile = serde_json::from_slice(&bytes)
        .map_err(|e| key_err(format!("{}: invalid encrypted file ({e})", path.display())))?;
    if file.format != SEALED_FORMAT {
        return Err(key_err(format!(
            "{}: unsupported secrets format '{}' (written by a newer 9AIHub?)",
            path.display(),
            file.format
        )));
    }
    match key.open(&file.check, CHECK_AAD) {
        Some(v) if v == CHECK_PLAIN => {}
        _ => {
            return Err(key_err(format!(
                "{}: the secrets key does not match this file (wrong {SECRETS_KEY_ENV} / \
                 {SECRETS_KEY_FILE_ENV}?). Nothing was changed",
                path.display()
            )))
        }
    }
    let mut out = BTreeMap::new();
    for (id, sealed) in file.entries {
        let plain = key.open(&sealed, &entry_aad(&id)).ok_or_else(|| {
            key_err(format!(
                "{}: entry '{id}' cannot be decrypted (file damaged or edited)",
                path.display()
            ))
        })?;
        let s = String::from_utf8(plain)
            .map_err(|_| key_err(format!("{}: entry '{id}' is not UTF-8", path.display())))?;
        out.insert(id, s);
    }
    Ok(out)
}

/// Encrypt `map` into the on-disk JSON form.
pub(crate) fn seal(map: &BTreeMap<String, String>, key: &SecretsKey) -> Result<Vec<u8>> {
    let mut entries = BTreeMap::new();
    for (id, v) in map {
        entries.insert(id.clone(), key.seal(v.as_bytes(), &entry_aad(id))?);
    }
    let file = SealedFile {
        format: SEALED_FORMAT.into(),
        check: key.seal(CHECK_PLAIN, CHECK_AAD)?,
        entries,
    };
    serde_json::to_vec_pretty(&file).map_err(|e| key_err(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SecretStore;

    fn key(b: u8) -> SecretsKey {
        SecretsKey::from_bytes([b; 32])
    }

    #[test]
    fn encrypted_secrets_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        let s = SecretStore::encrypted(&path, key(7));
        assert_eq!(s.backend(), "encrypted-file");
        assert!(s.is_encrypted());
        assert_eq!(s.get("acc_1").unwrap(), None);
        s.set("acc_1", "sk-ant-very-secret-1").unwrap();
        s.set("acc_2", "sk-proj-very-secret-2").unwrap();
        assert_eq!(
            s.get("acc_1").unwrap().as_deref(),
            Some("sk-ant-very-secret-1")
        );
        // A new handle with the same key reads it back.
        let s2 = SecretStore::encrypted(&path, key(7));
        assert_eq!(
            s2.get("acc_2").unwrap().as_deref(),
            Some("sk-proj-very-secret-2")
        );
        s2.delete("acc_1").unwrap();
        assert_eq!(s.get("acc_1").unwrap(), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn encrypted_file_is_not_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        let s = SecretStore::encrypted(&path, key(1));
        s.set("acc_1", "sk-ant-PLAINTEXT-MARKER").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("PLAINTEXT-MARKER"), "{text}");
        assert!(text.contains(SEALED_FORMAT));
        // Same plaintext twice gives different ciphertexts (random nonces).
        s.set("acc_2", "sk-ant-PLAINTEXT-MARKER").unwrap();
        let f: SealedFile = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_ne!(f.entries["acc_1"], f.entries["acc_2"]);
        // Swapping ciphertexts between ids is detected (id is associated data).
        let mut f = f;
        let a = f.entries["acc_1"].clone();
        f.entries.insert("acc_3".into(), a);
        std::fs::write(&path, serde_json::to_vec(&f).unwrap()).unwrap();
        assert!(s.get("acc_1").is_err());
    }

    #[test]
    fn wrong_key_is_refused_and_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        SecretStore::encrypted(&path, key(1))
            .set("acc_1", "sk-1")
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        let wrong = SecretStore::encrypted(&path, key(2));
        let err = wrong.get("acc_1").unwrap_err().to_string();
        assert!(err.contains("does not match"), "{err}");
        assert!(wrong.set("acc_2", "sk-2").is_err());
        assert!(wrong.delete("acc_1").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // The plaintext backend refuses an encrypted file instead of clobbering it.
        let plain = SecretStore::file_only(&path);
        let err = plain.set("acc_3", "sk-3").unwrap_err().to_string();
        assert!(err.contains(SECRETS_KEY_ENV), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn plaintext_file_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        SecretStore::file_only(&path)
            .set("acc_1", "sk-old")
            .unwrap();
        let s = SecretStore::encrypted(&path, key(9));
        assert_eq!(s.get("acc_1").unwrap().as_deref(), Some("sk-old"));
        s.seal_existing().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("sk-old"));
        assert_eq!(s.get("acc_1").unwrap().as_deref(), Some("sk-old"));
    }

    #[test]
    fn key_parsing_and_env() {
        let hex = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        assert_eq!(SecretsKey::parse(hex).unwrap().to_hex(), hex);
        let b64 = B64.encode([5u8; 32]);
        assert_eq!(SecretsKey::parse(&b64).unwrap().to_hex(), "05".repeat(32));
        for bad in ["", "short", &"zz".repeat(32), &B64.encode([1u8; 16])] {
            assert!(SecretsKey::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(format!("{:?}", key(3)), "SecretsKey(..)");
        assert_ne!(
            SecretsKey::generate().to_hex(),
            SecretsKey::generate().to_hex()
        );

        let none = SecretsKey::from_vars(|_| None).unwrap();
        assert!(none.is_none());
        let inline = SecretsKey::from_vars(|k| (k == SECRETS_KEY_ENV).then(|| hex.to_string()));
        assert!(inline.unwrap().is_some());
        let dir = tempfile::tempdir().unwrap();
        let kf = dir.path().join("key");
        std::fs::write(&kf, format!("{hex}\n")).unwrap();
        let kfs = kf.to_string_lossy().to_string();
        let from_file =
            SecretsKey::from_vars(|k| (k == SECRETS_KEY_FILE_ENV).then(|| kfs.clone())).unwrap();
        assert_eq!(from_file.unwrap().to_hex(), hex);
        let both = SecretsKey::from_vars(|_| Some(hex.to_string()));
        assert!(both.is_err());
        let missing = SecretsKey::from_vars(|k| {
            (k == SECRETS_KEY_FILE_ENV).then(|| "/nonexistent/9aihub.key".to_string())
        });
        assert!(missing.is_err());
    }
}
