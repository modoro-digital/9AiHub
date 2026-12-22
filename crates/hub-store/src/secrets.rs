//! Secret storage backends: OS keychain (via `keyring`), a 0600 JSON file, or
//! the same file encrypted with a key from the environment (ADR-010 §6).
//! Secret values are never logged.

use crate::sealed::{self, SecretsKey};
use crate::{fsutil, Paths, Result, SecretStore, StoreError};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SERVICE: &str = "9aihub";
const PROBE_USER: &str = "__9aihub_probe__";

/// Name of the marker file (next to `secrets.json`) that records the chosen backend.
pub const BACKEND_MARKER_FILE: &str = "secrets-backend";

pub(crate) enum Backend {
    Keychain,
    File {
        path: PathBuf,
        /// Serializes read-modify-write cycles within this process.
        lock: Mutex<()>,
    },
    /// `secrets.json` encrypted with XChaCha20-Poly1305 (ADR-010).
    Sealed {
        path: PathBuf,
        lock: Mutex<()>,
        key: SecretsKey,
    },
    /// The configured secrets key is unusable: every operation fails, so the
    /// hub never falls back to writing plaintext.
    Broken(String),
    /// In-memory stand-in for the keychain (tests only).
    #[cfg(test)]
    Memory(Mutex<BTreeMap<String, String>>),
}

pub(crate) struct Inner {
    primary: Backend,
    /// The other backend: read when a secret is missing from `primary`
    /// (then migrated), and cleaned on delete. None when forced to file.
    fallback: Option<Backend>,
    /// Where the choice came from, for `doctor`.
    source: &'static str,
}

fn entry(account_id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, account_id).map_err(|e| StoreError::Secret(e.to_string()))
}

fn probe_keychain() -> std::result::Result<(), String> {
    let e = keyring::Entry::new(SERVICE, PROBE_USER).map_err(|e| e.to_string())?;
    let value = format!("probe-{}", uuid::Uuid::new_v4().simple());
    e.set_password(&value).map_err(|e| e.to_string())?;
    let got = e.get_password().map_err(|e| e.to_string())?;
    let _ = e.delete_credential();
    if got != value {
        return Err("keychain returned a different value than written".into());
    }
    Ok(())
}

fn read_file(path: &Path) -> Result<BTreeMap<String, String>> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.iter().all(|b| b.is_ascii_whitespace()) => Ok(BTreeMap::new()),
        Ok(bytes) if sealed::is_sealed(&bytes) => Err(StoreError::Secret(format!(
            "{} is encrypted: set {} or {} to the key it was written with",
            path.display(),
            sealed::SECRETS_KEY_ENV,
            sealed::SECRETS_KEY_FILE_ENV
        ))),
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| StoreError::Secret(format!("{}: invalid JSON ({e})", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e.into()),
    }
}

fn write_file(path: &Path, map: &BTreeMap<String, String>) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(map).map_err(|e| StoreError::Secret(e.to_string()))?;
    fsutil::atomic_write(path, &bytes)
}

fn write_sealed(path: &Path, map: &BTreeMap<String, String>, key: &SecretsKey) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    fsutil::atomic_write(path, &sealed::seal(map, key)?)
}

fn marker_path(paths: &Paths) -> PathBuf {
    paths.secrets_file.with_file_name(BACKEND_MARKER_FILE)
}

/// The backend recorded on first use, if any ("keychain" | "file").
pub fn recorded_backend(paths: &Paths) -> Option<&'static str> {
    let text = std::fs::read_to_string(marker_path(paths)).ok()?;
    match text.trim() {
        "keychain" => Some("keychain"),
        "file" => Some("file"),
        _ => None,
    }
}

fn record_backend(paths: &Paths, name: &str) {
    let path = marker_path(paths);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = fsutil::atomic_write(&path, format!("{name}\n").as_bytes()) {
        tracing::warn!(path = %path.display(), error = %e, "cannot record the secrets backend");
    }
}

fn file_backend(path: &Path) -> Backend {
    Backend::File {
        path: path.to_path_buf(),
        lock: Mutex::new(()),
    }
}

impl Backend {
    fn name(&self) -> &'static str {
        match self {
            Backend::Keychain => "keychain",
            Backend::File { .. } => "file",
            Backend::Sealed { .. } | Backend::Broken(_) => "encrypted-file",
            #[cfg(test)]
            Backend::Memory(_) => "keychain",
        }
    }

    fn get(&self, account_id: &str) -> Result<Option<String>> {
        match self {
            Backend::Keychain => match entry(account_id)?.get_password() {
                Ok(v) => Ok(Some(v)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(e) => Err(StoreError::Secret(e.to_string())),
            },
            Backend::File { path, lock } => {
                let _g = lock.lock();
                Ok(read_file(path)?.remove(account_id))
            }
            Backend::Sealed { path, lock, key } => {
                let _g = lock.lock();
                Ok(sealed::read(path, key)?.remove(account_id))
            }
            Backend::Broken(e) => Err(StoreError::Secret(e.clone())),
            #[cfg(test)]
            Backend::Memory(m) => Ok(m.lock().get(account_id).cloned()),
        }
    }

    fn set(&self, account_id: &str, secret: &str) -> Result<()> {
        match self {
            Backend::Keychain => entry(account_id)?
                .set_password(secret)
                .map_err(|e| StoreError::Secret(e.to_string())),
            Backend::File { path, lock } => {
                let _g = lock.lock();
                let mut map = read_file(path)?;
                map.insert(account_id.to_string(), secret.to_string());
                write_file(path, &map)
            }
            Backend::Sealed { path, lock, key } => {
                let _g = lock.lock();
                let mut map = sealed::read(path, key)?;
                map.insert(account_id.to_string(), secret.to_string());
                write_sealed(path, &map, key)
            }
            Backend::Broken(e) => Err(StoreError::Secret(e.clone())),
            #[cfg(test)]
            Backend::Memory(m) => {
                m.lock().insert(account_id.to_string(), secret.to_string());
                Ok(())
            }
        }
    }

    fn delete(&self, account_id: &str) -> Result<()> {
        match self {
            Backend::Keychain => match entry(account_id)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(StoreError::Secret(e.to_string())),
            },
            Backend::File { path, lock } => {
                let _g = lock.lock();
                let mut map = read_file(path)?;
                if map.remove(account_id).is_some() {
                    write_file(path, &map)?;
                }
                Ok(())
            }
            Backend::Sealed { path, lock, key } => {
                let _g = lock.lock();
                let mut map = sealed::read(path, key)?;
                if map.remove(account_id).is_some() {
                    write_sealed(path, &map, key)?;
                }
                Ok(())
            }
            Backend::Broken(e) => Err(StoreError::Secret(e.clone())),
            #[cfg(test)]
            Backend::Memory(m) => {
                m.lock().remove(account_id);
                Ok(())
            }
        }
    }
}

impl SecretStore {
    /// Pick the backend. With a secrets key in the environment
    /// ([`sealed::SECRETS_KEY_ENV`] / [`sealed::SECRETS_KEY_FILE_ENV`]) the
    /// encrypted file is always used; an invalid key yields a store whose every
    /// operation fails (see [`SecretStore::open`] to fail early instead).
    pub fn new(paths: &Paths) -> Self {
        match SecretsKey::from_env() {
            Ok(Some(key)) => return Self::encrypted(&paths.secrets_file, key),
            Ok(None) => {}
            Err(e) => {
                tracing::error!(error = %e, "invalid secrets key; secrets are unavailable");
                return Self::single(Backend::Broken(e.to_string()), "forced");
            }
        }
        let forced_file = std::env::var("NINEAIHUB_SECRETS")
            .map(|v| v.eq_ignore_ascii_case("file"))
            .unwrap_or(false);
        if forced_file {
            tracing::info!(path = %paths.secrets_file.display(), "secrets: file backend (NINEAIHUB_SECRETS=file)");
            return Self::file_only(&paths.secrets_file);
        }
        Self::choose(paths, probe_keychain, || Backend::Keychain)
    }

    /// Pick the backend: the recorded one if any (so keys never "disappear" when
    /// keychain availability changes between runs), else probe and record.
    pub(crate) fn choose(
        paths: &Paths,
        probe: impl FnOnce() -> std::result::Result<(), String>,
        keychain: impl FnOnce() -> Backend,
    ) -> Self {
        let file = || file_backend(&paths.secrets_file);
        let (primary, fallback, source) = match recorded_backend(paths) {
            Some("file") => (file(), Some(keychain()), "recorded"),
            Some(_) => match probe() {
                Ok(()) => (keychain(), Some(file()), "recorded"),
                Err(reason) => {
                    // Keep the record: the keychain may be back next run, and keys
                    // saved to the file meanwhile are migrated then.
                    tracing::warn!(
                        path = %paths.secrets_file.display(),
                        %reason,
                        "recorded secrets backend is the OS keychain, but it is unavailable now; \
                         using the 0600 file for this run"
                    );
                    (file(), None, "temporary")
                }
            },
            None => match probe() {
                Ok(()) => {
                    record_backend(paths, "keychain");
                    (keychain(), Some(file()), "probed")
                }
                Err(reason) => {
                    tracing::warn!(
                        path = %paths.secrets_file.display(),
                        %reason,
                        "OS keychain unavailable; storing API keys in a 0600 file instead"
                    );
                    record_backend(paths, "file");
                    (file(), Some(keychain()), "probed")
                }
            },
        };
        Self {
            inner: Arc::new(Inner {
                primary,
                fallback,
                source,
            }),
        }
    }

    /// Like [`SecretStore::new`], but an invalid secrets key is an error.
    pub fn open(paths: &Paths) -> Result<Self> {
        SecretsKey::from_env()?;
        Ok(Self::new(paths))
    }

    /// Encrypted-file backend with `key` (ADR-010). A plaintext file at `path`
    /// is read once and encrypted on the next write.
    pub fn encrypted(path: &Path, key: SecretsKey) -> Self {
        Self::single(
            Backend::Sealed {
                path: path.to_path_buf(),
                lock: Mutex::new(()),
                key,
            },
            "forced",
        )
    }

    fn single(primary: Backend, source: &'static str) -> Self {
        Self {
            inner: Arc::new(Inner {
                primary,
                fallback: None,
                source,
            }),
        }
    }

    /// Whether secrets are encrypted at rest by 9AIHub itself (`encrypted-file`).
    pub fn is_encrypted(&self) -> bool {
        matches!(self.inner.primary, Backend::Sealed { .. })
    }

    /// Encrypt an existing plaintext `secrets.json` now (no-op when already
    /// encrypted or not using the encrypted backend).
    pub fn seal_existing(&self) -> Result<()> {
        if let Backend::Sealed { path, lock, key } = &self.inner.primary {
            let _g = lock.lock();
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e.into()),
            };
            if !sealed::is_sealed(&bytes) {
                let map = sealed::read(path, key)?;
                write_sealed(path, &map, key)?;
                tracing::info!(path = %path.display(), entries = map.len(), "encrypted the secrets file");
            }
        }
        Ok(())
    }

    /// File-only backend (tests, headless).
    pub fn file_only(path: &Path) -> Self {
        Self {
            inner: Arc::new(Inner {
                primary: file_backend(path),
                fallback: None,
                source: "forced",
            }),
        }
    }

    /// "keychain" or "file"
    pub fn backend(&self) -> &'static str {
        self.inner.primary.name()
    }

    /// How the backend was chosen: "recorded" (marker file from an earlier run),
    /// "probed" (first run; now recorded), "forced" (`NINEAIHUB_SECRETS=file`) or
    /// "temporary" (recorded keychain unavailable this run).
    pub fn backend_source(&self) -> &'static str {
        self.inner.source
    }

    pub fn get(&self, account_id: &str) -> Result<Option<String>> {
        if let Some(v) = self.inner.primary.get(account_id)? {
            return Ok(Some(v));
        }
        let Some(other) = &self.inner.fallback else {
            return Ok(None);
        };
        let v = match other.get(account_id) {
            Ok(Some(v)) => v,
            Ok(None) => return Ok(None),
            Err(e) => {
                tracing::debug!(error = %e, "secondary secrets backend unavailable");
                return Ok(None);
            }
        };
        // Migrate into the chosen backend; keep the old copy if that fails.
        match self.inner.primary.set(account_id, &v) {
            Ok(()) => {
                let _ = other.delete(account_id);
                tracing::info!(
                    account = account_id,
                    from = other.name(),
                    to = self.inner.primary.name(),
                    "migrated API key between secret backends"
                );
            }
            Err(e) => tracing::warn!(account = account_id, error = %e, "cannot migrate API key"),
        }
        Ok(Some(v))
    }

    pub fn set(&self, account_id: &str, secret: &str) -> Result<()> {
        self.inner.primary.set(account_id, secret)?;
        // A stale copy in the other backend would shadow nothing, but remove it anyway.
        if let Some(other) = &self.inner.fallback {
            let _ = other.delete(account_id);
        }
        Ok(())
    }

    /// Deleting a missing secret is not an error.
    pub fn delete(&self, account_id: &str) -> Result<()> {
        self.inner.primary.delete(account_id)?;
        if let Some(other) = &self.inner.fallback {
            let _ = other.delete(account_id);
        }
        Ok(())
    }
}
