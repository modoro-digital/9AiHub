# Client setup

`crates/hub-connect` knows where each supported tool keeps its settings. For **auto** clients,
`9aihub connect <client>` edits the config file for you; for **manual** clients it prints the exact
values to paste. The desktop app's **Connect** page does the same with one click.

```bash
9aihub clients                 # detected / connected / auto or manual, per client
9aihub connect <client>        # claude-code | opencode | codex | cline | cursor
9aihub disconnect <client>
```

Throughout this page, `<base>` is `http://127.0.0.1:31391`, `<key>` is your local `sk-hub-…` key
(`9aihub key --show`), and `<model>` is the default model handed to clients, `hub/balanced` unless
you changed `default_profile`.

## How `connect` keeps your config safe

- The first time 9AIHub modifies a file, it copies the original to `<file>.9aihub.bak`.
- Every write is atomic (temp file + rename) and keeps the file's permissions.
- What was changed, including any values that were overwritten, is recorded in
  `<file>.9aihub.json`. `disconnect` removes **only** 9AIHub's keys and restores the overwritten
  values, without clobbering edits you made in the meantime.
- A file that doesn't parse is **never** overwritten; you get an error instead.
- Running `connect` twice is a no-op.

## Claude Code (auto)

**File:** `~/.claude/settings.json`

```json
{
  "env": {
    "ANTHROPIC_BASE_URL": "http://127.0.0.1:31391",
    "ANTHROPIC_AUTH_TOKEN": "sk-hub-…"
  }
}
```

- `ANTHROPIC_BASE_URL` is the gateway root; Claude Code appends `/v1/messages`.
- `ANTHROPIC_AUTH_TOKEN` is sent as `Authorization: Bearer`. It takes precedence over a saved
  claude.ai login for requests, so traffic goes through 9AIHub using **your provider API keys**,
  never your subscription.
- 9AIHub deliberately does **not** set `ANTHROPIC_MODEL`. Claude Code keeps sending its own
  `claude-*` model names; the router resolves them (via `model_map`, the registry, or the default
  profile). Use `model_map` to send them anywhere you like.
- After connecting, restart running `claude` sessions; `/status` should show the 9AIHub base URL.
- If `env.ANTHROPIC_API_KEY` is also set in that file, Claude Code may warn about two credentials.
  Remove it if requests fail with 401.

Source: [Claude Code LLM gateway docs](https://code.claude.com/docs/en/llm-gateway-connect)

## OpenCode (auto)

**File:** `~/.config/opencode/opencode.json` (or `opencode.jsonc` if that's the only one present)

```json
{
  "provider": {
    "9aihub": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "9AIHub",
      "options": { "baseURL": "http://127.0.0.1:31391/v1", "apiKey": "sk-hub-…" },
      "models": { "hub/balanced": { "name": "9AIHub hub/balanced" } }
    }
  },
  "model": "9aihub/hub/balanced"
}
```

9AIHub writes OpenCode's V1 provider shape, which V2 still reads. Add more entries under `models`
(any `hub/*` profile or `provider/model`) to pick them in OpenCode's model list.

Sources: [OpenCode providers](https://opencode.ai/v1/docs/providers),
[V1 → V2 migration](https://opencode.ai/docs/migrate-v1)

## Codex CLI (manual in v0.1, auto in v0.2)

Codex CLI only talks to custom providers over the **OpenAI Responses API**
(`wire_api = "responses"`; Chat Completions support was removed). 9AIHub v0.1 serves
`/v1/chat/completions` and `/v1/messages`, not `/v1/responses`, so Codex can't use it yet.

The writer is already implemented and tested; it will be switched on together with `/v1/responses`
in v0.2. It will add to `~/.codex/config.toml`:

```toml
model_provider = "9aihub"
model = "hub/balanced"

[model_providers.9aihub]
name = "9AIHub"
base_url = "http://127.0.0.1:31391/v1"
wire_api = "responses"
experimental_bearer_token = "sk-hub-…"
```

Sources: [Codex advanced config](https://developers.openai.com/codex/config-advanced),
[config sample](https://developers.openai.com/codex/config-sample)

## Cline (manual)

Cline stores provider settings in VS Code's extension storage, which 9AIHub doesn't write.
In Cline, open **Settings** (gear icon) and set:

| Setting | Value |
|---|---|
| API Provider | OpenAI Compatible |
| Base URL | `http://127.0.0.1:31391/v1` |
| API Key | `sk-hub-…` |
| Model ID | `hub/balanced` (or any `hub/*` profile, or a concrete model) |

To disconnect, switch the API Provider back.

Source: [Cline: OpenAI-compatible providers](https://docs.cline.bot/provider-config/openai-compatible)

## Cursor (manual, needs a tunnel)

Cursor Settings → **Models** → **API Keys**: paste `sk-hub-…` as the OpenAI API key, enable
**Override OpenAI Base URL**, enter the base URL, then add a custom model named `hub/balanced` and
select it.

**Caveats:**

- **Cursor sends these requests from its own servers**, not from your machine, so
  `http://127.0.0.1:31391` is unreachable. You must expose 9AIHub through a tunnel (ngrok,
  cloudflared, …) and use that `https://…/v1` URL. Anyone with the URL still needs your `sk-hub`
  key, but you are now exposing a local service to the internet. Understand the risk first.
- The override applies to Chat/Agent only. Tab completion keeps using Cursor's models.
- The override is global: other OpenAI-family models in Cursor may be routed to it while it's on.
- To disconnect, turn **Override OpenAI Base URL** off and remove the custom model.

Sources: [Cursor forum: custom OpenAI-compatible API](https://forum.cursor.com/t/how-to-use-a-custom-openai-compatible-api-in-cursor-setup-limits-and-tips/171497),
[ngrok: Cursor with a local LLM](https://ngrok.com/docs/gateway/examples/cursor-local-llm)

## Any other tool

If it speaks OpenAI Chat Completions or Anthropic Messages, it works:

| Protocol | Base URL | Auth |
|---|---|---|
| OpenAI Chat Completions | `http://127.0.0.1:31391/v1` | `Authorization: Bearer sk-hub-…` |
| Anthropic Messages | `http://127.0.0.1:31391` | `x-api-key: sk-hub-…` or `Authorization: Bearer sk-hub-…` |

`GET /v1/models` lists every routable `provider/model` plus the `hub/*` profiles.

## Detection

`9aihub clients` reports a tool as *detected* when its config directory or binary exists:
`~/.claude`/`~/.claude.json`/`claude` on `PATH`; `~/.codex`/`codex`; `~/.config/opencode`/`opencode`;
the Cline extension (`saoudrizwan.claude-dev`) in `~/.vscode/extensions` or `~/.cursor/extensions`;
`~/.cursor`/`cursor`. *Connected* is only reported for auto clients, by checking that their config
points at this hub.
