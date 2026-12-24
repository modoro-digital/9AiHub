# Desktop app

`apps/desktop` is a Tauri 2 app with a React 19 + TypeScript + Tailwind UI. It runs the 9AIHub
server **in-process** (`hub-server` as a library) and lives in the system tray: closing the window
hides it, and **Quit 9AIHub** from the tray menu stops the router.

![Overview](images/overview.png)

## Screens

| Page | What's on it |
|---|---|
| **Overview** | Today's requests, tokens and dollars saved, active profile, health per provider, savings chart |
| **Live** | Streaming request log. Click a row for route reason, latency, time to first token, tokens, cost and Squeeze savings |
| **Providers** | Add keys (stored in the OS keychain), test a key, enable/disable accounts, see cooldowns and last errors |
| **Profiles** | Edit tiers, targets and daily budgets; choose the default profile |
| **Connect** | One-click connect/disconnect for auto clients; copy-paste instructions for manual ones |
| **Settings** | Squeeze on/off and limits, log retention, model map |

Press **⌘K** / **Ctrl+K** for the command palette.

## How it talks to the router

The UI uses the same local HTTP admin API as everything else ([admin-api.md](admin-api.md)): `/api/*`
plus Server-Sent Events on `/api/events`. Inside Tauri, the shell exposes one command,
`get_connection`, which returns the embedded server's base URL and local key once it's listening.
Because the UI is plain HTTP, the same build is also served headless by the CLI binary as the web
dashboard (`9aihub serve`, see [remote-dashboard.md](remote-dashboard.md)).

Don't run the desktop app and `9aihub serve` at the same time on the same port; they share one
config and database.

## Development

Prerequisites: Rust stable, Node.js 22, pnpm, and on Linux the Tauri system libraries:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev pkg-config
```

```bash
cd apps/desktop
pnpm install

pnpm dev:mock      # UI only, in the browser, against an in-memory fake hub (http://localhost:1420)
pnpm dev           # UI only, in the browser, against a running hub (see below)
pnpm tauri dev     # full desktop app: Rust shell + embedded server + hot-reloading UI
pnpm tauri build   # installers for the current OS (src-tauri/target/release/bundle/)
```

Checks (the same ones CI runs):

```bash
pnpm exec tsc --noEmit
pnpm lint
pnpm build
cargo check --manifest-path src-tauri/Cargo.toml
```

**Mock mode** (`VITE_MOCK=1`, used by `pnpm dev:mock` and `pnpm build:mock`) swaps the API client for
a stateful in-memory fake, so you can work on the UI without keys or a running router.

**Browser against a real hub:** run `9aihub`, then open
`http://localhost:1420/?token=<admin token>` (`9aihub key --show` prints it; the proxy key is not
accepted by the admin API). The token is kept in `localStorage`. Set
`VITE_HUB_URL=http://127.0.0.1:31391` if the hub isn't on the page's origin. Debug builds of the hub
allow the `localhost:1420` origin; for a release build set `NINEAIHUB_DEV_CORS=1`.

The Tauri shell's `get_connection` returns `{base_url, api_key, admin_token}`: the UI uses the
admin token for `/api/*` and only shows the proxy `api_key` on the Connect screen. If the configured
port already serves 9AIHub (for example `9aihub serve` is running; detected through the `/health`
signature), the app attaches to it and reads both keys from the shared `config.toml` instead of
failing with "port in use".

`src-tauri` is a standalone Cargo project (it isn't a member of the root workspace), so build it with
`--manifest-path` or from inside `src-tauri/`.

## Icons

`pnpm icons` regenerates `src-tauri/icons/` from `scripts/gen-icons.py` (needs Python 3).

## Releases

Desktop bundles are built by `.github/workflows/release.yml` with `tauri-action` for macOS (Apple
Silicon and Intel), Windows and Linux (AppImage, deb), and attached to the draft GitHub Release.
They are **not code-signed** yet: macOS users need **System Settings → Privacy & Security → Open Anyway** the first time (right-click → Open no longer works on macOS 15+), and Windows
SmartScreen will warn.
