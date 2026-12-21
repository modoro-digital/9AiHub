//! Secret storage backends: OS keychain (via `keyring`) or a 0600 JSON file.
//! Secret values are never logged.

use crate::{fsutil, Paths, Result, SecretStore, StoreError};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SERVICE: &str = "9aihub";
const PROBE_USER: &str = "__9aihub_probe__";

pub(crate) enum Backend {
    Keychain,
    File {
        path: PathBuf,
        /// Serializes read-modify-write cycles within this process.
        lock: Mutex<()>,
    },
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

impl SecretStore {
    pub fn new(paths: &Paths) -> Self {
        let forced_file = std::env::var("NINEAIHUB_SECRETS")
            .map(|v| v.eq_ignore_ascii_case("file"))
            .unwrap_or(false);
        if forced_file {
            tracing::info!(path = %paths.secrets_file.display(), "secrets: file backend (NINEAIHUB_SECRETS=file)");
            return Self::file_only(&paths.secrets_file);
        }
        match probe_keychain() {
            Ok(()) => Self {
                inner: Arc::new(Backend::Keychain),
            },
            Err(reason) => {
                tracing::warn!(
                    path = %paths.secrets_file.display(),
                    %reason,
                    "OS keychain unavailable; storing API keys in a 0600 file instead"
                );
                Self::file_only(&paths.secrets_file)
            }
        }
    }

    /// File-only backend (tests, headless).
    pub fn file_only(path: &Path) -> Self {
        Self {
            inner: Arc::new(Backend::File {
                path: path.to_path_buf(),
                lock: Mutex::new(()),
            }),
        }
    }

    /// "keychain" or "file"
    pub fn backend(&self) -> &'static str {
        match *self.inner {
            Backend::Keychain => "keychain",
            Backend::File { .. } => "file",
        }
    }

    pub fn get(&self, account_id: &str) -> Result<Option<String>> {
        match &*self.inner {
            Backend::Keychain => match entry(account_id)?.get_password() {
                Ok(v) => Ok(Some(v)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(e) => Err(StoreError::Secret(e.to_string())),
            },
            Backend::File { path, lock } => {
                let _g = lock.lock();
                Ok(read_file(path)?.remove(account_id))
            }
        }
    }

    pub fn set(&self, account_id: &str, secret: &str) -> Result<()> {
        match &*self.inner {
            Backend::Keychain => entry(account_id)?
                .set_password(secret)
                .map_err(|e| StoreError::Secret(e.to_string())),
            Backend::File { path, lock } => {
                let _g = lock.lock();
                let mut map = read_file(path)?;
                map.insert(account_id.to_string(), secret.to_string());
                write_file(path, &map)
            }
        }
    }

    /// Deleting a missing secret is not an error.
    pub fn delete(&self, account_id: &str) -> Result<()> {
        match &*self.inner {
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
        }
    }
}
