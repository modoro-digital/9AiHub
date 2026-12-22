# Contributing to 9AIHub

Thanks for helping. 9AIHub is MIT-licensed and built in the open for developers everywhere.
Issues, provider updates, docs fixes and code are all welcome.

**Easiest first contribution:** add a provider or fix a model price. That's a TOML pull request;
see [docs/adding-a-provider.md](docs/adding-a-provider.md).

## Ground rules

- Be kind. We follow the [Code of Conduct](CODE_OF_CONDUCT.md).
- Security issues go through a private advisory, **not** a public issue. See [SECURITY.md](SECURITY.md).
- **No copied code.** Don't paste code from other projects unless its license is compatible with MIT
  and you add attribution to [NOTICE](NOTICE). Learning from how other tools work is fine; copying is not.
- **Official APIs only.** We don't accept providers that scrape web UIs, intercept traffic, or reuse
  subscription OAuth tokens.
- For anything bigger than a bug fix or provider file, open an issue first so we can agree on the approach.

## Development setup

### Requirements

- **Rust stable** (MSRV 1.85). `rust-toolchain.toml` selects stable with `rustfmt` and `clippy`.
- For the desktop app: **Node.js 22** and **pnpm** (`corepack enable` or `npm i -g pnpm`).
- On Linux, D-Bus headers for the keychain integration (needed for every build) and the Tauri
  system libraries (desktop app only):

  ```bash
  sudo apt-get install -y pkg-config libdbus-1-dev                                       # all builds
  sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev  # desktop
  ```

  macOS needs the Xcode command line tools; Windows needs the MSVC build tools and WebView2
  (preinstalled on Windows 10/11).

### Build and test

```bash
cargo build                                              # workspace (all crates + 9aihub binary)
cargo test --workspace                                   # unit, golden-fixture and property tests
cargo clippy --workspace --all-targets -- -D warnings    # must be clean
cargo fmt --all                                          # format before committing
cargo run -p nineaihub                                   # run the CLI
```

Useful targeted runs:

```bash
cargo test -p hub-registry                               # after editing providers/*.toml
cargo test -p hub-squeeze --test fixtures aggregate_savings_report -- --nocapture   # savings table
```

To try the router without touching your real config, point it at a scratch directory:

```bash
NINEAIHUB_HOME=$(mktemp -d) NINEAIHUB_SECRETS=file cargo run -p nineaihub
```

### Desktop app

```bash
cd apps/desktop
pnpm install
pnpm dev:mock        # UI in the browser with a fake hub, no keys needed
pnpm tauri dev       # full app
pnpm exec tsc --noEmit && pnpm lint && pnpm build
```

More in [docs/desktop.md](docs/desktop.md).

## Project layout

See [docs/architecture.md](docs/architecture.md) for the crate map. In short: `crates/hub-*` are
libraries (most of them pure and I/O-free), `crates/cli` is the `9aihub` binary, `providers/*.toml`
is the model catalog, and `apps/desktop` is the Tauri app.

Code conventions: `#![forbid(unsafe_code)]`, `thiserror` in libraries and `anyhow` only in glue,
no `unwrap()` outside tests, never log secrets or prompt bodies.

## Translations

The README is translated in [`docs/i18n/`](docs/i18n/) (`README.<lang>.md`). The English
[README.md](README.md) is the source of truth; translations may lag behind and say so at the top.

- **Change English first.** When you edit README.md, you don't have to update every language in the
  same pull request. Open an issue or note in the PR which sections changed so translators can follow.
- **Keep the structure identical.** Same sections in the same order, same tables, and the explicit
  anchors (`<a id="quick-start"></a>` and friends) before each heading, so the quick links and FAQ
  links work in every language. Link to those anchors, not to translated heading slugs.
- **Don't translate code.** Code blocks must match the English README byte for byte. Also keep
  commands, config keys, CLI flags, URLs and product, provider and tool names as they are.
- **Paths are two levels down.** Link to `../../docs/...`, `../../LICENSE`, `../../docs/images/...`.
- **Write for developers.** Natural, technically fluent prose beats a word-for-word rendering.
- **Adding a language?** Add it to the language row in README.md and in every translation.

Before opening the PR, check that every relative link and `#anchor` in the files you touched
resolves (GitHub's preview of the file is a quick way to click through them).

## Commits

We use [Conventional Commits](https://www.conventionalcommits.org/):

```
feat(router): honor Retry-After on 503
fix(squeeze): keep pytest assertion diffs
feat(providers): add Mistral
docs: clarify Cursor tunnel setup
ci: cache pnpm store
```

Types: `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`. Scope is usually the
crate without the `hub-` prefix (`router`, `squeeze`, `translate`, …), or `providers`, `desktop`, `cli`.
Mark breaking changes with `!` (`feat(config)!: …`) and explain them in the body.

## Pull request checklist

- [ ] `cargo fmt --all --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace` passes
- [ ] New behavior has tests (golden fixtures for translators and Squeeze filters, table tests for the router)
- [ ] Desktop changes: `pnpm exec tsc --noEmit`, `pnpm lint` and `pnpm build` pass in `apps/desktop`
- [ ] Provider changes: `# verified: <date> <url>` comments updated, `BUILTIN_PROVIDER_FILES` updated for new files
- [ ] User-facing changes are noted in [CHANGELOG.md](CHANGELOG.md) under *Unreleased*
- [ ] Docs updated if behavior or config changed
- [ ] No secrets, API keys or personal data in code, fixtures or logs

## Releasing (maintainers)

1. Update `version` in the root `Cargo.toml`, `apps/desktop/package.json` and
   `apps/desktop/src-tauri/{Cargo.toml,tauri.conf.json}`.
2. Move *Unreleased* entries in `CHANGELOG.md` under the new version.
3. Tag `vX.Y.Z` and push the tag. `release.yml` builds the CLI binaries and desktop bundles into a
   **draft** release. Review it, then publish.
