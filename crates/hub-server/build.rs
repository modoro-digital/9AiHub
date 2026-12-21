//! `embed-ui` feature: embed the built web UI (`apps/desktop/dist`) when it
//! exists. A missing build is a warning, not an error, so `cargo build
//! --features embed-ui` still works without the frontend toolchain; the
//! server then serves no UI unless `NINEAIHUB_UI_DIR` is set.
//! `NINEAIHUB_EMBED_UI_DIR` points at another build directory.

use std::path::PathBuf;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(embedded_ui)");
    println!("cargo::rerun-if-env-changed=NINEAIHUB_EMBED_UI_DIR");
    if std::env::var_os("CARGO_FEATURE_EMBED_UI").is_none() {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let dir = std::env::var_os("NINEAIHUB_EMBED_UI_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../apps/desktop/dist"));
    let dir = dir.canonicalize().unwrap_or(dir);
    println!("cargo::rerun-if-changed={}", dir.display());
    if dir.join("index.html").is_file() {
        println!("cargo::rustc-cfg=embedded_ui");
        println!(
            "cargo::rustc-env=NINEAIHUB_EMBEDDED_UI_DIR={}",
            dir.display()
        );
    } else {
        println!(
            "cargo::warning=embed-ui: {} has no index.html (run `pnpm build` in apps/desktop); \
             the web UI is not embedded",
            dir.display()
        );
    }
}
