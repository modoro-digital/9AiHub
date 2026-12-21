//! Safe file helpers: one-time backups, atomic writes, PATH lookup.

use crate::Result;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// `<file><suffix>` next to `file`, e.g. `settings.json.9aihub.bak`.
pub fn sibling(file: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = file.file_name().map(OsString::from).unwrap_or_default();
    name.push(suffix);
    file.with_file_name(name)
}

pub fn backup_path(file: &Path) -> PathBuf {
    sibling(file, ".9aihub.bak")
}

pub fn state_path(file: &Path) -> PathBuf {
    sibling(file, ".9aihub.json")
}

/// Read a file; `Ok(None)` when it does not exist.
pub fn read_opt(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Copy `file` to `<file>.9aihub.bak` unless the file is missing or a backup
/// already exists (the first backup is the pristine pre-9AIHub copy).
/// Returns the backup path when one was created.
pub fn backup_once(file: &Path) -> Result<Option<PathBuf>> {
    let bak = backup_path(file);
    if !file.exists() || bak.exists() {
        return Ok(None);
    }
    fs::copy(file, &bak)?;
    Ok(Some(bak))
}

/// Write via temp file + rename in the same directory. Keeps the existing
/// file's permissions; new files are created owner-only on Unix because they
/// hold an API key.
pub fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = sibling(path, ".9aihub.tmp");
    let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
    }
    match existing_perms {
        Some(p) => fs::set_permissions(&tmp, p)?,
        None => set_private(&tmp)?,
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(unix)]
fn set_private(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_private(_path: &Path) -> Result<()> {
    Ok(())
}

/// Find an executable named `name` in `dirs` (no extra deps).
pub fn find_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let candidates: Vec<String> = if cfg!(windows) {
        ["", ".exe", ".cmd", ".bat"]
            .iter()
            .map(|ext| format!("{name}{ext}"))
            .collect()
    } else {
        vec![name.to_string()]
    };
    dirs.iter()
        .flat_map(|d| candidates.iter().map(move |c| d.join(c)))
        .find(|p| p.is_file())
}

/// Directories from the process `PATH`.
pub fn system_path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}
