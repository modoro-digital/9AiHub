# ADR-019: `9aihub connect deepseek-harness` (alias `dsh`)

**Status:** Accepted
**Date:** 2026-12-25 · **Feature:** client connect
**Author:** 10x-Team (Architect + Security + SDE)
**Builds on:** the hub-connect safety model (`crates/hub-connect`, docs/clients.md)

## Context
DeepSeek Harness (`dsh`, <https://github.com/deepseek-ai/deepseek-harness>, MIT, developer preview)
is DeepSeek's open-source agent harness. It runs as a local Web UI (`npx @deepseek-ai/dsh web`) or a
desktop app. A radar item asked for `9aihub connect dsh` first and a plugin later.

Verified at the source (README, `docs/user/guide/providers.md`, package READMEs of
`llm-deepseek`, `llm-deepseek-api-key`, `credentials-local`, `app-boot`, `deepseek-auth`):

- Home directory: `$DSH_HOME`, default `~/.dsh` (`%USERPROFILE%\.dsh` on Windows).
- Its built-in DeepSeek route (`deepseek-official`) speaks **Anthropic Messages**. Its base URL is
  the explicit `baseURL`, then `$DEEPSEEK_BASE_URL`, then `https://api.deepseek.com/anthropic`;
  requests go to `<base>/v1/messages` (a final `/v1` is reused). The key is `DEEPSEEK_API_KEY`,
  sent as `x-api-key`.
- The launcher (CLI and desktop host, `loadLayeredEnv`) reads `$DSH_HOME/.env`, and that file may
  set `DEEPSEEK_BASE_URL` (a project `.env` may not).
- With a base URL other than the official one, the route requests no model listing and offers
  its built-in catalog (`deepseek-flash`, `deepseek-v4-pro`).
- Custom providers exist too (`llm-pi-ai` entries in `$DSH_HOME/profiles/<profile>/cordis.patch.yml`
  with `api: openai-completions | openai-responses | anthropic-messages`), but that file is a YAML
  Cordis patch list whose layout varies by profile (`web`, `desktop`, custom).
- Credential precedence: `$DSH_HOME/.credentials.yaml` (keys saved on the Models page) beats the
  launch environment, which beats the project `.env`, which beats `$DSH_HOME/.env`.

## Decision
Add an **auto** client `deepseek-harness` (display name "DeepSeek Harness", alias `dsh`) that edits
the dotenv file `~/.dsh/.env`:

```
DEEPSEEK_BASE_URL=<hub root>      # http://127.0.0.1:31391, Anthropic Messages
DEEPSEEK_API_KEY=<sk-hub-… key>
```

- A small format-preserving dotenv document joins the JSON/TOML ones, so the usual safety model
  applies unchanged: one `.9aihub.bak` backup, atomic writes, a sidecar recording previous values,
  `disconnect` restores only our two keys, and every other line (comments, blank lines, other
  variables, `export` lines) is kept verbatim.
- **No model slots.** dsh has no environment variable for the model, so it keeps sending
  `deepseek-flash` / `deepseek-v4-pro`. The router resolves those bare ids (a DeepSeek account,
  any provider listing them, else the default profile); users who want another target add a hub
  `model_map` such as `"deepseek-*" = "hub/best"`.
- Detection: `~/.dsh` or a `dsh` binary on `PATH`.
- We do not edit `cordis.patch.yml` (YAML, profile-specific, a full-entry override that could
  drop user providers). No dsh plugin.

## Consequences
- Works for `dsh web`, `npx @deepseek-ai/dsh web` and the desktop app after a restart.
- A key saved on dsh's Models page, or an exported `DEEPSEEK_API_KEY`, wins over `.env`; requests
  then carry that key to the hub and fail with 401. `connect` warns when `.credentials.yaml`
  holds a `DEEPSEEK_API_KEY` entry; docs say to clear it (Models page, **Clear API key**) or unset
  the variable.
- `DEEPSEEK_BASE_URL` also moves dsh's DeepSeek **account** route to the hub; sign-in chat does not
  work while connected (use the API-key route). DeepSeek web search/fetch release a key only to
  the configured origin, so the hub key is not sent to DeepSeek.
- A custom `DSH_HOME` is not followed; the printed instructions name the file to edit by hand.
- Image uploads try dsh's `/v1/files` first; the hub has no Files API, so dsh falls back to inline
  images (documented behaviour of the adapter).
