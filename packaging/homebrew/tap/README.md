# modoro-digital/homebrew-tap

Homebrew tap for [9AIHub](https://github.com/modoro-digital/9AiHub), the local AI router for
Claude Code, Codex, Cursor, Cline, OpenCode and other coding agents.

## Install

```bash
brew install modoro-digital/tap/9aihub
```

This works on macOS (Apple Silicon and Intel) and on Linux (x86_64 and aarch64) with Homebrew.
It installs the prebuilt `9aihub` command from the
[GitHub release](https://github.com/modoro-digital/9AiHub/releases), checked against the
release's SHA-256 sums. The web dashboard is built into the binary.

The formula's name is `nineaihub` (Homebrew class names cannot start with a digit). `9aihub` is
an alias, so both `modoro-digital/tap/9aihub` and `modoro-digital/tap/nineaihub` work.

Homebrew 6 asks you to trust third-party taps. Installing by the full name above trusts this one
formula. To use the short name (`brew upgrade nineaihub`, `brew services start nineaihub`):

```bash
brew trust --formula modoro-digital/tap/nineaihub
```

## Run

```bash
9aihub serve                     # dashboard at http://127.0.0.1:31391/
brew services start nineaihub    # or: run in the background and start at login
9aihub doctor                    # check the setup
```

`brew services` logs go to `$(brew --prefix)/var/log/9aihub.log`.

## Update

```bash
brew update && brew upgrade nineaihub
```

## Desktop app

There is no cask for the desktop app yet. The app is not signed or notarized by Apple, and Homebrew
does not accept casks that fail macOS Gatekeeper checks. Download the `.dmg` from the
[release page](https://github.com/modoro-digital/9AiHub/releases) instead, or use the CLI and
open the dashboard in your browser.

## Maintenance

`Formula/nineaihub.rb` is generated. The 9AIHub release workflow renders it from
`packaging/homebrew/nineaihub.rb.in` with `scripts/update-homebrew-formula.sh` and pushes it here
when a release is published. Do not edit it by hand.
