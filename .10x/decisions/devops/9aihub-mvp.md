# DevOps — 9aihub-mvp
CI (.github/workflows/ci.yml): fmt, clippy -D warnings, tests on ubuntu/macos/windows; desktop job (tsc, lint, build, cargo check src-tauri); cargo-deny (advisories non-blocking).
Release (release.yml, tag v*): 9aihub binaries for linux x64/arm64, macOS x64/arm64, windows x64 + SHA256SUMS; Tauri bundles (unsigned) → one draft GitHub Release.
Linux deps: libwebkit2gtk-4.1-dev, libayatana-appindicator3-dev, librsvg2-dev, libdbus-1-dev, pkg-config.
Rollback: releases are drafts; users downgrade by installing previous binary; config/DB migrations are additive.
Not yet run on GitHub runners. Code signing/notarization: v0.2.
