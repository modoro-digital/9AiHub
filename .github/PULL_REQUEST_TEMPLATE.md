## What & why

<!-- What does this change, and why? Link issues: "Closes #123". -->

## How was it tested?

<!-- Commands run, fixtures added, clients tried. -->

## Checklist

- [ ] Title follows [Conventional Commits](https://www.conventionalcommits.org/) (e.g. `feat(router): …`, `feat(providers): add Mistral`)
- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] Tests added or updated for new behavior
- [ ] Desktop changes: `pnpm exec tsc --noEmit && pnpm lint && pnpm build` in `apps/desktop`
- [ ] Provider changes: `# verified: <date> <url>` lines updated; new files added to `BUILTIN_PROVIDER_FILES`
- [ ] Docs and `CHANGELOG.md` (*Unreleased*) updated for user-facing changes
- [ ] No API keys, `sk-hub` keys, or personal data in code, fixtures, or screenshots
- [ ] No code copied from other projects without a compatible license and a NOTICE entry
