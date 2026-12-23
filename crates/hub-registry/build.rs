//! Records `BUILTIN_SEQUENCE` (ADR-013): the committer time (unix seconds) of the last
//! commit that touched `providers/`. A downloaded catalog is applied only when its
//! `sequence` is newer, so an old cached catalog never downgrades a newer binary.
//!
//! `NINEAIHUB_BUILTIN_CATALOG_SEQ` overrides it (builds without git, e.g. Docker);
//! without git and without the variable it is 0 (any valid catalog applies).

use std::path::PathBuf;
use std::process::Command;

fn git_time(root: &PathBuf, args: &[&str]) -> Option<u64> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()?.trim().parse().ok()
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let root = manifest.join("../..");
    let providers = root.join("providers");
    println!("cargo::rerun-if-env-changed=NINEAIHUB_BUILTIN_CATALOG_SEQ");
    println!("cargo::rerun-if-changed={}", providers.display());
    let seq = std::env::var("NINEAIHUB_BUILTIN_CATALOG_SEQ")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .or_else(|| {
            git_time(
                &root,
                &[
                    "log",
                    "-1",
                    "--format=%ct",
                    "--",
                    providers.to_str().unwrap_or("providers"),
                ],
            )
        })
        .or_else(|| git_time(&root, &["log", "-1", "--format=%ct"]))
        .unwrap_or(0);
    println!("cargo::rustc-env=NINEAIHUB_BUILTIN_CATALOG_SEQ={seq}");
}
