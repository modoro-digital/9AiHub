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
///
/// The backup is created owner-only (0600 on Unix) without following a
/// symlink at the backup path; a symlinked `file` is backed up by content.
/// An existing backup is tightened to 0600 as well.
pub fn backup_once(file: &Path) -> Result<Option<PathBuf>> {
    let bak = backup_path(file);
    if fs::symlink_metadata(&bak).is_ok() {
        if !is_symlink(&bak) {
            set_private(&bak)?;
        }
        return Ok(None);
    }
    let contents = match fs::read(file) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut f = match create_private(&bak) {
        Ok(f) => f,
        // Another process made the backup first: theirs is the pristine one.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if let Err(e) = f.write_all(&contents).and_then(|()| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(&bak);
        return Err(e.into());
    }
    Ok(Some(bak))
}

/// What [`write_atomic_report`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOutcome {
    /// The file actually written (the symlink target when `path` is a link).
    pub written: PathBuf,
    /// Unix mode bits of the file before the write, when it existed and
    /// allowed group/other access: the write tightened it to 0600.
    pub tightened_from: Option<u32>,
}

/// [`write_atomic_report`] without the details.
pub fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    write_atomic_report(path, contents).map(|_| ())
}

/// Atomically replace `path` with `contents`.
///
/// - The temp file lives in the destination directory, has a random name and
///   is created with `create_new` (`O_EXCL`: never follows or reuses an
///   existing path, so a planted symlink cannot redirect the write) and mode
///   0600 from the start, so the content is never readable by others.
/// - Symlinks are preserved: when `path` is a symlink (e.g. a dotfiles-managed
///   `~/.claude/settings.json`), its target is resolved and replaced, and the
///   link keeps pointing at it.
/// - The result is always mode 0600 on Unix. Every file hub-connect writes
///   holds (or held) the hub key, so a previously more permissive file is
///   deliberately tightened; [`WriteOutcome::tightened_from`] reports it.
/// - Concurrent writers never see each other's temp files; the last rename
///   wins and the file is always one complete version.
pub fn write_atomic_report(path: &Path, contents: &str) -> Result<WriteOutcome> {
    let target = resolve_symlinks(path)?;
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&dir)?;
    let tightened_from = fs::metadata(&target).ok().and_then(|m| loose_mode(&m));

    let (tmp, mut f) = create_temp_in(&dir, &target)?;
    let written = f.write_all(contents.as_bytes()).and_then(|()| f.sync_all());
    drop(f);
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    if let Err(e) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(WriteOutcome {
        written: target,
        tightened_from,
    })
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Follow `path` through any symlinks to the file that should be written.
/// Works for dangling links too (the target will be created).
fn resolve_symlinks(path: &Path) -> Result<PathBuf> {
    if !is_symlink(path) {
        return Ok(path.to_path_buf());
    }
    if let Ok(real) = fs::canonicalize(path) {
        return Ok(real);
    }
    // Dangling link: resolve one hop at a time.
    let mut cur = path.to_path_buf();
    for _ in 0..40 {
        if !is_symlink(&cur) {
            return Ok(cur);
        }
        let next = fs::read_link(&cur)?;
        cur = match cur.parent() {
            Some(parent) if next.is_relative() => parent.join(next),
            _ => next,
        };
    }
    Err(std::io::Error::other(format!("too many levels of symlinks: {}", path.display())).into())
}

/// A fresh, owner-only temp file next to `target`.
fn create_temp_in(dir: &Path, target: &Path) -> std::io::Result<(PathBuf, fs::File)> {
    let base = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut last_err = None;
    for _ in 0..16 {
        let tmp = dir.join(format!(".{base}.9aihub.{:016x}.tmp", random_u64()));
        match create_private(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last_err = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("could not create a temp file")))
}

/// `create_new` (O_CREAT | O_EXCL: fails on any existing path, symlinks
/// included) with mode 0600 on Unix.
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let f = o.open(path)?;
    // The umask can only remove bits; make the mode exact anyway.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(f)
}

/// Random enough for temp names (no extra deps): std's per-process random
/// hash keys mixed with the time, the pid and a counter.
fn random_u64() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.write_u32(std::process::id());
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        h.write_u128(d.as_nanos());
    }
    h.finish()
}

#[cfg(unix)]
fn loose_mode(m: &fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    let mode = m.permissions().mode() & 0o777;
    (mode & 0o077 != 0).then_some(mode)
}

#[cfg(not(unix))]
fn loose_mode(_m: &fs::Metadata) -> Option<u32> {
    None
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

#[cfg(test)]
mod tests {
    use super::*;

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect()
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn new_file_is_private_and_no_temp_left() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("sub/settings.json");
        let out = write_atomic_report(&f, "{\"k\":1}\n").unwrap();
        assert_eq!(out.written, f);
        assert_eq!(out.tightened_from, None);
        assert_eq!(fs::read_to_string(&f).unwrap(), "{\"k\":1}\n");
        #[cfg(unix)]
        assert_eq!(mode(&f), 0o600);
        assert!(leftovers(f.parent().unwrap()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn permissive_file_is_tightened_and_reported() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("settings.json");
        fs::write(&f, "{}").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
        let out = write_atomic_report(&f, "{\"key\":\"sk-hub-x\"}").unwrap();
        assert_eq!(out.tightened_from, Some(0o644));
        assert_eq!(mode(&f), 0o600);
        // Already private: nothing to report.
        let out = write_atomic_report(&f, "{}").unwrap();
        assert_eq!(out.tightened_from, None);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_is_preserved_and_target_updated() {
        let d = tempfile::tempdir().unwrap();
        let dotfiles = d.path().join("dotfiles");
        let claude = d.path().join(".claude");
        fs::create_dir_all(&dotfiles).unwrap();
        fs::create_dir_all(&claude).unwrap();
        let real = dotfiles.join("settings.json");
        fs::write(&real, "{\"a\":1}").unwrap();
        let link = claude.join("settings.json");
        std::os::unix::fs::symlink("../dotfiles/settings.json", &link).unwrap();

        let out = write_atomic_report(&link, "{\"a\":2}").unwrap();
        assert_eq!(out.written, fs::canonicalize(&real).unwrap());
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "{\"a\":2}");
        assert_eq!(mode(&real), 0o600);
        assert!(leftovers(&dotfiles).is_empty() && leftovers(&claude).is_empty());

        // Backup of a symlinked file: a private regular file with the content.
        let bak = backup_once(&link).unwrap().unwrap();
        assert_eq!(bak, claude.join("settings.json.9aihub.bak"));
        assert!(!fs::symlink_metadata(&bak).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&bak).unwrap(), "{\"a\":2}");
        assert_eq!(mode(&bak), 0o600);
        assert_eq!(backup_once(&link).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn dangling_symlink_creates_the_target() {
        let d = tempfile::tempdir().unwrap();
        let link = d.path().join("settings.json");
        std::os::unix::fs::symlink("real/settings.json", &link).unwrap();
        write_atomic(&link, "{}").unwrap();
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            fs::read_to_string(d.path().join("real/settings.json")).unwrap(),
            "{}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn backup_is_private_and_never_follows_a_planted_link() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.toml");
        fs::write(&f, "a = 1\n").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
        let bak = backup_once(&f).unwrap().unwrap();
        assert_eq!(mode(&bak), 0o600);
        assert_eq!(fs::read_to_string(&bak).unwrap(), "a = 1\n");

        // A symlink planted at the backup path is not written through.
        let g = d.path().join("other.toml");
        fs::write(&g, "b = 2\n").unwrap();
        let victim = d.path().join("victim");
        fs::write(&victim, "untouched").unwrap();
        std::os::unix::fs::symlink(&victim, backup_path(&g)).unwrap();
        assert_eq!(backup_once(&g).unwrap(), None);
        assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
    }

    #[test]
    fn existing_backup_is_kept_and_tightened() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("c.json");
        fs::write(&f, "new").unwrap();
        fs::write(backup_path(&f), "pristine").unwrap();
        assert_eq!(backup_once(&f).unwrap(), None);
        assert_eq!(fs::read_to_string(backup_path(&f)).unwrap(), "pristine");
        #[cfg(unix)]
        assert_eq!(mode(&backup_path(&f)), 0o600);
        assert_eq!(backup_once(&d.path().join("missing")).unwrap(), None);
    }

    #[test]
    fn concurrent_writers_last_one_wins_with_valid_content() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("settings.json");
        let handles: Vec<_> = (0..4)
            .map(|t| {
                let f = f.clone();
                std::thread::spawn(move || {
                    for i in 0..200 {
                        let body = format!(
                            "{{\"writer\":{t},\"i\":{i},\"pad\":\"{}\"}}",
                            "x".repeat(i * 7)
                        );
                        write_atomic(&f, &body).unwrap();
                        let seen = fs::read_to_string(&f).unwrap();
                        serde_json::from_str::<serde_json::Value>(&seen).expect("valid JSON");
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["i"], 199);
        assert!(leftovers(d.path()).is_empty());
    }
}
