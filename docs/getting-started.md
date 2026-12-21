# Getting started

From install to your first routed request in about two minutes.

## 1. Install

**From source** (Rust 1.85 or newer):

```bash
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

The package is called `nineaihub`; the binary it installs is `9aihub`. On Linux, install the
D-Bus headers first (used for the OS keychain): `sudo apt-get install pkg-config libdbus-1-dev`
on Debian/Ubuntu, `sudo dnf install pkgconf dbus-devel` on Fedora.

**Prebuilt binary:** download the archive for your platform from
[Releases](https://github.com/modoro-digital/9AiHub/releases), check it against `SHA256SUMS.txt`,
and put `9aihub` (or `9aihub.exe`) on your `PATH`:

```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
tar -xzf 9aihub-v0.2.0-x86_64-unknown-linux-gnu.tar.gz
sudo mv 9aihub-v0.2.0-x86_64-unknown-linux-gnu/9aihub /usr/local/bin/
```

On macOS, binaries are not notarized yet. If Gatekeeper blocks the binary, run
`xattr -d com.apple.quarantine ./9aihub`.

**Desktop app:** grab the installer for your OS from the same release. It includes the router, so
you don't need the CLI to use it. See [desktop.md](desktop.md).

**Homebrew:** coming soon.

## 2. Start the router

```bash
9aihub            # same as `9aihub serve`
```

On first run 9AIHub creates `config.toml` (see [configuration.md](configuration.md)) with a random
local client key (`sk-hub-…`) and the built-in profiles, then listens on `http://127.0.0.1:31391`.

Check it from another terminal:

```bash
curl http://127.0.0.1:31391/health
9aihub status
```

## 3. Add a provider key

Keys are read from **stdin** so they never end up in your shell history or process list (run
without a pipe and you'll be prompted instead):

```bash
echo "$ANTHROPIC_API_KEY"  | 9aihub add-key anthropic
echo "$OPENROUTER_API_KEY" | 9aihub add-key openrouter --label personal
echo "$DEEPSEEK_API_KEY"   | 9aihub add-key deepseek
```

- `--label` names the account (handy when you add several keys for one provider).
- `--base-url` overrides the provider's URL for this account (for example a remote Ollama).
- Keys are stored in your OS keychain. Set `NINEAIHUB_SECRETS=file` to use a `0600` file instead.

Built-in provider ids: `anthropic`, `openai`, `gemini`, `openrouter`, `deepseek`, `ollama`, `zai`,
`minimax`, `moonshot`, `dashscope`, `xai`, `mistral`, `groq`, `cerebras`, `cohere`, `together`,
`fireworks`, `nvidia`, `nebius`, `siliconflow`, `hyperbolic`, `chutes`. List them with
`9aihub providers`; the full table is in the [README](../README.md#supported-providers).

**Ollama** needs no API key, but the router only uses providers that have an enabled account, so
register it too: `9aihub add-key ollama` (no key is asked for). Add `--base-url` if Ollama isn't
on `http://127.0.0.1:11434`.

You can add as many providers as you like. The default `hub/balanced` profile uses whatever you have
configured and skips the rest (the route reason says `no enabled <provider> account`).

## 4. Connect your coding tool

```bash
9aihub clients                 # what's installed, what's connected, auto or manual
9aihub connect claude-code     # or: opencode
```

For Claude Code, restart any running `claude` sessions and run `/status`: it should show the
9AIHub base URL. For Codex, restart `codex` after `9aihub connect codex`. For Cline and Cursor,
`9aihub connect <client>` prints the exact settings
to paste. See [clients.md](clients.md).

Undo at any time:

```bash
9aihub disconnect claude-code
```

## 5. Watch it work

- Desktop app: the **Live** page streams each request with its route reason, tokens, cost and
  Squeeze savings.
- CLI: `9aihub status`.

## Troubleshooting

Run `9aihub doctor` first. It checks your config file, the port, the database, the secrets backend
and client connections. `9aihub doctor --network` also sends a tiny test request through each enabled
account (the router must be running).

| Symptom | Likely cause |
|---|---|
| `401` from 9AIHub | The client isn't sending your `sk-hub-…` proxy key (`9aihub key --show` prints it). Tools must use the proxy key, not the `sk-hub-admin-…` admin token. |
| `403` from `/api/*` | The admin API only answers this computer directly: no tunnels or reverse proxies. |
| `no enabled account` | You asked for a provider/model you have no key for. Add one, or use a `hub/*` profile. |
| Claude Code warns about two credentials | `ANTHROPIC_API_KEY` is also set in `~/.claude/settings.json` or your shell; remove it. |
| Port 31391 in use | Another 9AIHub (maybe the desktop app) is already running, or change `port` in `config.toml`. |
| Keychain errors on a headless Linux box | Use `NINEAIHUB_SECRETS=file`. |
