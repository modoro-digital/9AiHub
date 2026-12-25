# Client setup

`crates/hub-connect` knows where each supported tool keeps its settings. For **auto** clients,
`9aihub connect <client>` edits the config file for you; for **manual** clients it prints the exact
values to paste. The desktop app's **Connect tools** page does the same with one click, and lets
you map each tool's model settings to any 9AIHub target.

```bash
9aihub clients                                  # detected / connected / auto or manual, per client
9aihub connect <client>                         # see the table below for ids
9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap
9aihub disconnect <client>
```

Throughout this page, `<base>` is `http://127.0.0.1:31391`, `<key>` is your local `sk-hub-…` proxy
key (`9aihub key --show`; never use the `sk-hub-admin-…` admin token in a tool), and `<model>` is the default model handed to clients, `hub/balanced` unless
you changed `default_profile`.

| Client | id | Setup | Model mapping (`--map` keys) | Detected by |
|---|---|---|---|---|
| Claude Code | `claude-code` | auto | `opus`, `sonnet`, `haiku`, `subagent`, `model` | `~/.claude`, `~/.claude.json`, `claude` |
| Codex CLI | `codex` | auto | `model` | `~/.codex`, `codex` |
| OpenCode | `opencode` | auto | `model`, `small_model` | `~/.config/opencode`, `~/.local/share/opencode`, `opencode` |
| Qwen Code | `qwen-code` | auto | `model` | `~/.qwen`, `qwen` |
| Factory Droid | `droid` | auto | `primary`, `fast`, `strong` | `~/.factory`, `droid` |
| DeepSeek Harness | `deepseek-harness` (alias `dsh`) | auto | – (see below) | `~/.dsh`, `dsh` |
| Cline | `cline` | manual | – | `~/.cline`, extension `saoudrizwan.claude-dev` |
| Kilo Code | `kilo-code` | manual | – | extension `kilocode.kilo-code`, `kilo` |
| Roo Code | `roo-code` | manual | – | extension `rooveterinaryinc.roo-cline` |
| Continue | `continue` | manual | – | `~/.continue`, extension `continue.continue` |
| Zed | `zed` | manual | – | `~/.config/zed`, `zed` / `zeditor` |
| Crush | `crush` | manual | – | `~/.config/crush`, `crush` |
| Goose | `goose` | manual | – | `~/.config/goose`, `goose` |
| Aider | `aider` | manual | – | `~/.aider.conf.yml`, `aider` |
| Cursor | `cursor` | not supported | – | `~/.cursor`, `cursor` |

Extensions are looked up in `~/.vscode/extensions` and `~/.cursor/extensions`.

## How `connect` keeps your config safe

- The first time 9AIHub modifies a file, it copies the original to `<file>.9aihub.bak`.
- Every write is atomic (temp file + rename) and keeps the file's permissions.
- What was changed, including any values that were overwritten, is recorded in
  `<file>.9aihub.json`. `disconnect` removes **only** 9AIHub's keys and restores the overwritten
  values, without clobbering edits you made in the meantime.
- A file that doesn't parse is **never** overwritten; you get an error instead.
- Running `connect` twice is a no-op.
- Model mappings are recorded the same way. Each `connect` applies exactly the mapping you pass:
  an override from an earlier connect that is missing now is undone (its previous value restored),
  and `disconnect` restores everything.

## Model mapping

Without mappings, tools send their own model names and the router resolves them (`model_map`, the
registry, or the default profile). A mapping writes the tool's own model setting so it asks 9AIHub
for the target you picked: a routing profile (`hub/best`, `hub/cheap`, …) or a concrete
`provider/model` (`zai/glm-4.6`, `openai/gpt-5`, …). In the desktop app, open a tool on the
Connect page; each row is one setting, the **Test** panel sends a tiny request per mapped model
through the proxy, and **Manual config** shows the exact file content for the current mapping.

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
- Without mappings, 9AIHub does **not** set any model variable. Claude Code keeps sending its own
  `claude-*` model names; the router resolves them (via `model_map`, the registry, or the default
  profile).
- Model mapping sets these documented variables in the same `env` block
  ([model configuration](https://code.claude.com/docs/en/model-config)):

  | `--map` key | Variable | Effect |
  |---|---|---|
  | `opus` | `ANTHROPIC_DEFAULT_OPUS_MODEL` | what the `opus` alias (and plan mode) uses |
  | `sonnet` | `ANTHROPIC_DEFAULT_SONNET_MODEL` | what the `sonnet` alias uses |
  | `haiku` | `ANTHROPIC_DEFAULT_HAIKU_MODEL` | what the `haiku` alias and background tasks use |
  | `subagent` | `CLAUDE_CODE_SUBAGENT_MODEL` | model for subagents |
  | `model` | `ANTHROPIC_MODEL` | model sessions start on |

  Claude Code may say it doesn't recognize a non-Claude model id and assume a context window; see
  [Correct the window for a gateway or custom model ID](https://code.claude.com/docs/en/model-config#correct-the-window-for-a-gateway-or-custom-model-id).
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

Model mapping: `model` replaces the default model and `small_model` sets OpenCode's model for
lightweight tasks such as titles ([config](https://opencode.ai/v1/docs/config)); both are added to
the provider's `models`.

Sources: [OpenCode providers](https://opencode.ai/v1/docs/providers),
[V1 → V2 migration](https://opencode.ai/docs/migrate-v1)

## Codex CLI (auto)

Codex CLI only talks to custom providers over the **OpenAI Responses API**
(`wire_api = "responses"`; Chat Completions support was removed). 9AIHub serves it at
`POST /v1/responses` and routes every request to any provider (Anthropic, Gemini, OpenAI-compatible,
local), with fallback and Squeeze. `9aihub connect codex` adds to `~/.codex/config.toml`:

```toml
model_provider = "9aihub"
model = "hub/balanced"

[model_providers.9aihub]
name = "9AIHub"
base_url = "http://127.0.0.1:31391/v1"
wire_api = "responses"
experimental_bearer_token = "sk-hub-…"
```

Top-level keys go above the first `[table]`; comments and other tables are kept. The key is inlined
with `experimental_bearer_token` (a documented `ModelProviderInfo` field, sent as
`Authorization: Bearer`), so you don't have to export an `env_key` variable before starting Codex.
Restart `codex` after connecting.

Model mapping: `model` sets Codex's top-level `model`, the model every request asks 9AIHub for
(`9aihub connect codex --map model=hub/best`). Without it, the hub's default model is used.
`disconnect` removes `model_provider`, the `[model_providers.9aihub]` table and restores your
previous `model`.

What 9AIHub's `/v1/responses` supports (stateless, the subset Codex and common SDKs use):

- `input` as a string or items: messages (`input_text`, `output_text`, `input_image`), `function_call`
  / `function_call_output`, Codex's freeform `custom_tool_call` / `custom_tool_call_output`
  (e.g. `apply_patch`), and `reasoning` items. Signed thinking from Anthropic models is returned in
  the reasoning item's `encrypted_content` and restored on the next turn; OpenAI's encrypted
  reasoning is dropped (other providers can't read it). `instructions`, `tools` (`function`,
  `custom`, `namespace`), `tool_choice`, `max_output_tokens`, `temperature`, `top_p`,
  `reasoning.effort` and `stream` are honoured.
- Streaming emits `response.created`, `response.in_progress`, `response.output_item.added` / `.done`,
  `response.content_part.*`, `response.output_text.delta` / `.done`, `response.reasoning_text.*`,
  `response.function_call_arguments.*`, `response.custom_tool_call_input.*`, then
  `response.completed` (or `response.incomplete` / `response.failed`), each with a
  `sequence_number`.
- Not supported: `previous_response_id`, `conversation`, `background` and `item_reference`
  (400: send the full conversation, as Codex does with `store = false`); `GET`/`DELETE
  /v1/responses/{id}`. Hosted tools (`web_search`, `file_search`, `computer_use`,
  `code_interpreter`, ...) are dropped and named in the `x-9aihub-warning` response header.
  `store`, `include`, `prompt_cache_key`, `parallel_tool_calls` and `text` are accepted and ignored.

Sources: [Codex advanced config](https://developers.openai.com/codex/config-advanced),
[config reference](https://developers.openai.com/codex/config-reference),
[`ModelProviderInfo`](https://github.com/openai/codex/blob/main/codex-rs/model-provider-info/src/lib.rs),
[Responses API](https://platform.openai.com/docs/api-reference/responses),
[streaming events](https://platform.openai.com/docs/api-reference/responses-streaming)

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

## Cursor (not supported in v0.1)

Cursor sends requests for custom models ("Override OpenAI Base URL") **from Cursor's own servers**,
not from your computer, so a hub on `http://127.0.0.1:31391` is not reachable from Cursor.

Exposing 9AIHub to the internet (a tunnel such as ngrok/cloudflared, or a public address) is **not
supported in v0.1 and not recommended**. Only the `/v1` proxy key would be exposed (the admin API
refuses non-loopback and tunnelled requests), but anyone who obtains that key can spend your
provider credits, and abuse or runaway costs are hard to notice.

Use **Cline**, **OpenCode** or **Claude Code** instead: they call 9AIHub directly from your machine.
`9aihub connect cursor` prints this explanation.

Source: [Cursor forum: custom OpenAI-compatible API](https://forum.cursor.com/t/how-to-use-a-custom-openai-compatible-api-in-cursor-setup-limits-and-tips/171497)

## Qwen Code (auto)

**File:** `~/.qwen/settings.json`

```json
{
  "security": { "auth": { "selectedType": "openai" } },
  "env": { "NINEAIHUB_PROXY_KEY": "sk-hub-…" },
  "modelProviders": {
    "openai": [
      {
        "id": "hub/balanced",
        "name": "9AIHub hub/balanced",
        "baseUrl": "http://127.0.0.1:31391/v1",
        "envKey": "NINEAIHUB_PROXY_KEY"
      }
    ]
  },
  "model": { "name": "hub/balanced" }
}
```

Your other `modelProviders` entries are kept; 9AIHub adds or replaces only its own entry (matched by
`id`) and restores `selectedType` and `model.name` on disconnect. The key lives in the settings
`env` block, Qwen Code's lowest-priority key source. Map `model` to choose the default.

Sources: [Model providers](https://qwenlm.github.io/qwen-code-docs/en/users/configuration/model-providers/),
[Authentication](https://qwenlm.github.io/qwen-code-docs/en/users/configuration/auth/)

## Factory Droid (auto)

**File:** `~/.factory/settings.json`, array `customModels`

```json
{
  "customModels": [
    {
      "id": "9aihub-primary",
      "model": "hub/balanced",
      "displayName": "9AIHub · hub/balanced",
      "provider": "anthropic",
      "baseUrl": "http://127.0.0.1:31391",
      "apiKey": "sk-hub-…"
    }
  ]
}
```

`primary` is always added (default model); map `fast` and `strong` to add two more entries. Pick
them with `/model` in droid. Entries you added yourself are untouched.

Source: [Custom models (BYOK)](https://docs.factory.ai/model-independence/byok)

## DeepSeek Harness (auto)

**File:** `~/.dsh/.env` (`$DSH_HOME/.env`; a custom `DSH_HOME` is not followed, add the lines there
by hand). `9aihub connect dsh` is the same as `9aihub connect deepseek-harness`.

```dotenv
DEEPSEEK_BASE_URL=http://127.0.0.1:31391
DEEPSEEK_API_KEY=sk-hub-…
```

[DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) (`dsh`, MIT) loads this file at
start (`dsh web`, `npx @deepseek-ai/dsh web` and the desktop app), so restart it after connecting.
Its built-in DeepSeek route speaks **Anthropic Messages**: it posts to `<base>/v1/messages` with the
key in `x-api-key`. Other lines in the file are kept as they are.

- **Models:** dsh has no model variable. It keeps sending `deepseek-flash` and `deepseek-v4-pro`,
  which the router sends to your DeepSeek account (or any provider listing them, else the default
  profile). To use another target, add a hub `model_map`, e.g. `"deepseek-*" = "hub/best"`.
- **A saved key wins.** A key saved on dsh's **Settings → Models** page
  (`~/.dsh/.credentials.yaml`) or an exported `DEEPSEEK_API_KEY` outranks `.env`, and requests then
  fail with 401. Clear it (**Clear API key**) or unset the variable; `connect` warns about a saved key.
- **Account sign-in** uses the same base URL, so DeepSeek account chat does not work while
  connected; use the API-key route.
- Custom providers in `profiles/<profile>/cordis.patch.yml` (OpenAI Chat, Responses, Anthropic
  Messages) also work with `http://127.0.0.1:31391/v1`, but 9AIHub does not edit that file.

Sources: [`dsh-llm-deepseek` (`baseURL`, `$DEEPSEEK_BASE_URL`)](https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/llm/llm-deepseek/README.md),
[app boot (`$DSH_HOME/.env`)](https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/boot/app-boot/README.md),
[credential precedence](https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/credentials/credentials-local/README.md),
[Configure models](https://github.com/deepseek-ai/deepseek-harness/blob/main/docs/user/guide/providers.md)

## Kilo Code (manual)

Settings → Providers → Custom provider: Provider ID `9aihub`, Provider API **OpenAI Compatible**,
Base URL `<base>/v1`, API key `<key>`, model `<model>` (add any `hub/*` profile or
`provider/model`). Source: [Kilo Code: OpenAI compatible](https://kilo.ai/docs/providers/openai-compatible)

## Roo Code (manual)

Settings (gear) → API Provider **OpenAI Compatible**, Base URL `<base>/v1`, API Key `<key>`, Model
`<model>`. Source: [Roo Code: OpenAI compatible](https://docs.roocode.com/providers/openai-compatible)

## Continue (manual)

`~/.continue/config.yaml` (add only the `models` entry if the file exists):

```yaml
name: 9AIHub
version: 1.0.0
schema: v1
models:
  - name: 9AIHub hub/balanced
    provider: openai
    model: hub/balanced
    apiBase: http://127.0.0.1:31391/v1
    apiKey: sk-hub-…
    roles:
      - chat
      - edit
      - apply
```

9AIHub reads (never writes) this file to report Continue as connected.
Source: [Continue: OpenAI provider](https://docs.continue.dev/customize/model-providers/top-level/openai)

## Zed (manual)

In Zed's `settings.json`:

```json
"language_models": {
  "openai_compatible": {
    "9AIHub": {
      "api_url": "http://127.0.0.1:31391/v1",
      "available_models": [
        { "name": "hub/balanced", "display_name": "9AIHub hub/balanced", "max_tokens": 128000 }
      ]
    }
  }
}
```

Then paste `<key>` for the 9AIHub provider in the Agent Panel settings (Zed keeps keys in the system
keychain). Zed's settings file allows comments, so 9AIHub doesn't edit it.
Source: [Zed: use API access](https://zed.dev/docs/ai/use-api-access)

## Crush (manual)

`~/.config/crush/crushrc`:

```bash
provider add 9aihub --type completions --base-url "http://127.0.0.1:31391/v1" --api-key "sk-hub-…"
model add 9aihub/hub/balanced --name "9AIHub hub/balanced" --context-window 128000 --default-max-tokens 8192
```

Then pick the model with ctrl+l. Source: [Crush README: custom providers](https://github.com/charmbracelet/crush#custom-providers)

## Goose (manual)

`goose configure` → Configure Providers → **OpenAI**: `OPENAI_API_KEY` = `<key>`, `OPENAI_HOST` =
`<base>`, base path `v1/chat/completions` (the default), model `<model>`. Or set
`GOOSE_PROVIDER=openai GOOSE_MODEL=<model> OPENAI_HOST=<base> OPENAI_API_KEY=<key>`.
Source: [Goose providers](https://block.github.io/goose/docs/getting-started/providers)

## Aider (manual)

`~/.aider.conf.yml` (or a repo's `.aider.conf.yml`):

```yaml
openai-api-base: http://127.0.0.1:31391/v1
openai-api-key: sk-hub-…
model: openai/hub/balanced
```

The `openai/` prefix tells aider the endpoint is OpenAI-compatible.
Sources: [OpenAI compatible APIs](https://aider.chat/docs/llms/openai-compat.html),
[.aider.conf.yml](https://aider.chat/docs/config/aider_conf.html)

## Not supported

- **Gemini CLI** only speaks Google's Gemini API; 9AIHub serves OpenAI Chat Completions and
  Anthropic Messages, so there is nothing to point it at.
- **Amp** documents no setting for a custom model endpoint.

## Any other tool

If it speaks OpenAI Chat Completions or Anthropic Messages, it works:

| Protocol | Base URL | Auth |
|---|---|---|
| OpenAI Chat Completions | `http://127.0.0.1:31391/v1` | `Authorization: Bearer sk-hub-…` |
| Anthropic Messages | `http://127.0.0.1:31391` | `x-api-key: sk-hub-…` or `Authorization: Bearer sk-hub-…` |

`GET /v1/models` lists every routable `provider/model` plus the `hub/*` profiles.

## Detection

A tool is *detected* when one of the paths or binaries in the table above exists. *Connected* means
the auto client's config points at this hub, or, for Continue, Zed, Crush, Goose and Aider, that
their config file mentions this hub's address (read-only check). Cline, Kilo Code, Roo Code and
Cursor keep settings in app storage that 9AIHub doesn't read, so they never show as connected.
