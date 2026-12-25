//! Per-client knowledge: where each tool keeps its config, what 9AIHub writes
//! there, and the manual instructions shown in the UI.

use crate::doc::{self, kp, ConfigDoc, DotenvDoc, JsonDoc, Setting, State, TomlDoc};
use crate::fsutil;
use crate::ojson::select;
use crate::{
    ClientDetails, ClientInfo, ConnectError, ConnectOptions, ConnectReport, Env, HubEndpoint,
    ModelSlot, Result,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Our provider id inside client configs (Codex, OpenCode).
pub const PROVIDER_ID: &str = "9aihub";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Json,
    Toml,
    /// Flat `KEY=value` file (DeepSeek Harness `~/.dsh/.env`).
    Dotenv,
}

/// Normalized hub root without trailing `/` or `/v1`.
pub fn hub_root(base_url: &str) -> String {
    let t = base_url.trim().trim_end_matches('/');
    t.strip_suffix("/v1").unwrap_or(t).to_string()
}

fn openai_base(hub: &HubEndpoint) -> String {
    format!("{}/v1", hub_root(&hub.base_url))
}

/// Does `url` point at this hub (root or `/v1`)?
fn points_to_hub(url: &str, hub: &HubEndpoint) -> bool {
    hub_root(url).eq_ignore_ascii_case(&hub_root(&hub.base_url))
}

fn parse_doc(format: Format, text: &str, file: &Path) -> Result<Box<dyn ConfigDoc>> {
    let name = file.display().to_string();
    Ok(match format {
        Format::Json => Box::new(JsonDoc::parse(text, &name)?),
        Format::Toml => Box::new(TomlDoc::parse(text, &name)?),
        Format::Dotenv => Box::new(DotenvDoc::parse(text)),
    })
}

fn load_doc(format: Format, file: &Path) -> Option<Box<dyn ConfigDoc>> {
    let text = fsutil::read_opt(file).ok()??;
    parse_doc(format, &text, file).ok()
}

// --------------------------------------------------------------- paths ----

fn claude_settings(env: &Env) -> PathBuf {
    env.home.join(".claude").join("settings.json")
}

fn codex_config(env: &Env) -> PathBuf {
    env.home.join(".codex").join("config.toml")
}

fn opencode_dir(env: &Env) -> PathBuf {
    env.home.join(".config").join("opencode")
}

/// `opencode.json`, or `opencode.jsonc` when only that exists.
fn opencode_config(env: &Env) -> PathBuf {
    let dir = opencode_dir(env);
    let json = dir.join("opencode.json");
    let jsonc = dir.join("opencode.jsonc");
    if !json.exists() && jsonc.exists() {
        jsonc
    } else {
        json
    }
}

fn qwen_settings(env: &Env) -> PathBuf {
    env.home.join(".qwen").join("settings.json")
}

fn droid_settings(env: &Env) -> PathBuf {
    env.home.join(".factory").join("settings.json")
}

/// DeepSeek Harness home. dsh uses `$DSH_HOME`, default `~/.dsh`
/// (`%USERPROFILE%\.dsh` on Windows); we use the default.
fn dsh_home(env: &Env) -> PathBuf {
    env.home.join(".dsh")
}

/// `$DSH_HOME/.env`: the dsh launcher (CLI and desktop) loads it as the
/// lowest environment layer, and it may set `DEEPSEEK_BASE_URL`.
fn dsh_env_file(env: &Env) -> PathBuf {
    dsh_home(env).join(".env")
}

fn dir_has_prefix(dir: &Path, prefix: &str) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(prefix))
        })
        .unwrap_or(false)
}

// ------------------------------------------------------------ registry ----

/// Static facts about a supported tool.
pub(crate) struct ClientDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Official setup docs for the values 9AIHub writes or shows.
    pub docs: &'static str,
    /// Wire protocol the tool uses against 9AIHub.
    pub protocol: Protocol,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Protocol {
    Anthropic,
    OpenAi,
}

impl Protocol {
    fn as_str(self) -> &'static str {
        match self {
            Protocol::Anthropic => "anthropic",
            Protocol::OpenAi => "openai",
        }
    }
}

/// Registry in display order (`crate::SUPPORTED` mirrors the ids).
pub(crate) const DEFS: &[ClientDef] = &[
    ClientDef {
        id: "claude-code",
        name: "Claude Code",
        description: "Anthropic's terminal coding agent. Map its Opus, Sonnet and Haiku tiers to any 9AIHub model.",
        docs: "https://code.claude.com/docs/en/llm-gateway-connect",
        protocol: Protocol::Anthropic,
    },
    ClientDef {
        id: "codex",
        name: "Codex CLI",
        description: "OpenAI's coding agent for the terminal, via 9AIHub's Responses API (/v1/responses).",
        docs: "https://developers.openai.com/codex/config-advanced",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "opencode",
        name: "OpenCode",
        description: "Open-source terminal agent. 9AIHub becomes a provider with a main and a small model.",
        docs: "https://opencode.ai/v1/docs/providers",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "qwen-code",
        name: "Qwen Code",
        description: "Qwen's open-source CLI agent, set up as an OpenAI-compatible model provider.",
        docs: "https://qwenlm.github.io/qwen-code-docs/en/users/configuration/model-providers/",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "droid",
        name: "Factory Droid",
        description: "Factory's agent CLI. Adds up to three 9AIHub custom models (BYOK) to its model picker.",
        docs: "https://docs.factory.ai/model-independence/byok",
        protocol: Protocol::Anthropic,
    },
    ClientDef {
        id: "deepseek-harness",
        name: "DeepSeek Harness",
        description: "DeepSeek's open-source agent harness (dsh). Its DeepSeek route talks Anthropic Messages to 9AIHub.",
        docs: "https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/llm/llm-deepseek/README.md",
        protocol: Protocol::Anthropic,
    },
    ClientDef {
        id: "cline",
        name: "Cline",
        description: "Autonomous coding agent for VS Code, via its OpenAI Compatible provider.",
        docs: "https://docs.cline.bot/provider-config/openai-compatible",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "kilo-code",
        name: "Kilo Code",
        description: "Open-source agent for VS Code and JetBrains, via a custom OpenAI Compatible provider.",
        docs: "https://kilo.ai/docs/providers/openai-compatible",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "roo-code",
        name: "Roo Code",
        description: "Multi-mode coding agent for VS Code, via its OpenAI Compatible provider.",
        docs: "https://docs.roocode.com/providers/openai-compatible",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "continue",
        name: "Continue",
        description: "Open-source IDE assistant. Add 9AIHub as a model in config.yaml.",
        docs: "https://docs.continue.dev/customize/model-providers/top-level/openai",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "zed",
        name: "Zed",
        description: "Fast collaborative editor. Its agent panel can use 9AIHub as an OpenAI-compatible provider.",
        docs: "https://zed.dev/docs/ai/use-api-access",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "crush",
        name: "Crush",
        description: "Charm's glamorous terminal coding agent, via a custom completions provider.",
        docs: "https://github.com/charmbracelet/crush#custom-providers",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "goose",
        name: "Goose",
        description: "Block's open-source on-machine agent, via its OpenAI provider with a custom host.",
        docs: "https://block.github.io/goose/docs/getting-started/providers",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "aider",
        name: "Aider",
        description: "AI pair programming in your terminal, via an OpenAI-compatible API base.",
        docs: "https://aider.chat/docs/llms/openai-compat.html",
        protocol: Protocol::OpenAi,
    },
    ClientDef {
        id: "cursor",
        name: "Cursor",
        description: "AI code editor. Its custom endpoints are called from Cursor's cloud, so a local hub can't be used.",
        docs: "https://forum.cursor.com/t/how-to-use-a-custom-openai-compatible-api-in-cursor-setup-limits-and-tips/171497",
        protocol: Protocol::OpenAi,
    },
];

/// Short names accepted wherever a client id is (`dsh` → `deepseek-harness`).
pub(crate) fn canonical(id: &str) -> &str {
    match id {
        "dsh" => "deepseek-harness",
        other => other,
    }
}

pub(crate) fn def(id: &str) -> Option<&'static ClientDef> {
    DEFS.iter().find(|d| d.id == id)
}

fn display_name(id: &str) -> Option<&'static str> {
    def(id).map(|d| d.name)
}

// --------------------------------------------------------- model slots ----

/// A model setting the user can map to any 9AIHub target.
pub(crate) struct SlotDef {
    pub key: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Where it lives, for display (`env.ANTHROPIC_DEFAULT_OPUS_MODEL`).
    pub setting: &'static str,
    /// Key path holding the model id.
    pub read: &'static [&'static str],
    /// Prefix the client stores before our model id (`9aihub/` in OpenCode).
    pub strip: &'static str,
    /// Falls back to the hub's default model when unset.
    pub uses_default: bool,
}

/// Claude Code model env vars. All of these are documented on
/// https://code.claude.com/docs/en/model-config ("Environment variables" /
/// model aliases): `ANTHROPIC_DEFAULT_{OPUS,SONNET,HAIKU}_MODEL` set what the
/// `opus`/`sonnet`/`haiku` aliases resolve to, `CLAUDE_CODE_SUBAGENT_MODEL`
/// the subagent model and `ANTHROPIC_MODEL` the model sessions start on.
/// They can be set in the `env` block of `~/.claude/settings.json`.
const CLAUDE_SLOTS: &[SlotDef] = &[
    SlotDef {
        key: "opus",
        label: "Opus",
        description: "Most capable tier: the `opus` alias and plan mode.",
        setting: "env.ANTHROPIC_DEFAULT_OPUS_MODEL",
        read: &["env", "ANTHROPIC_DEFAULT_OPUS_MODEL"],
        strip: "",
        uses_default: false,
    },
    SlotDef {
        key: "sonnet",
        label: "Sonnet",
        description: "Everyday tier: the `sonnet` alias and the usual default.",
        setting: "env.ANTHROPIC_DEFAULT_SONNET_MODEL",
        read: &["env", "ANTHROPIC_DEFAULT_SONNET_MODEL"],
        strip: "",
        uses_default: false,
    },
    SlotDef {
        key: "haiku",
        label: "Haiku",
        description: "Fast tier: the `haiku` alias and background tasks.",
        setting: "env.ANTHROPIC_DEFAULT_HAIKU_MODEL",
        read: &["env", "ANTHROPIC_DEFAULT_HAIKU_MODEL"],
        strip: "",
        uses_default: false,
    },
    SlotDef {
        key: "subagent",
        label: "Subagents",
        description: "Model used by subagents (Task tool).",
        setting: "env.CLAUDE_CODE_SUBAGENT_MODEL",
        read: &["env", "CLAUDE_CODE_SUBAGENT_MODEL"],
        strip: "",
        uses_default: false,
    },
    SlotDef {
        key: "model",
        label: "Startup model",
        description: "Model new sessions start on (otherwise Claude Code picks one).",
        setting: "env.ANTHROPIC_MODEL",
        read: &["env", "ANTHROPIC_MODEL"],
        strip: "",
        uses_default: false,
    },
];

/// OpenCode `model` and `small_model` ("a separate model for lightweight
/// tasks like title generation"). Source: https://opencode.ai/v1/docs/config
const OPENCODE_SLOTS: &[SlotDef] = &[
    SlotDef {
        key: "model",
        label: "Main model",
        description: "Default model for the agent.",
        setting: "model",
        read: &["model"],
        strip: "9aihub/",
        uses_default: true,
    },
    SlotDef {
        key: "small_model",
        label: "Small model",
        description: "Lightweight tasks such as session titles.",
        setting: "small_model",
        read: &["small_model"],
        strip: "9aihub/",
        uses_default: false,
    },
];

const QWEN_SLOTS: &[SlotDef] = &[SlotDef {
    key: "model",
    label: "Model",
    description: "Default model (`model.name`), added under modelProviders.openai.",
    setting: "model.name",
    read: &["model", "name"],
    strip: "",
    uses_default: true,
}];

const DROID_SLOTS: &[SlotDef] = &[
    SlotDef {
        key: "primary",
        label: "Primary",
        description: "Custom model “9AIHub · <model>” in Droid's /model picker.",
        setting: "customModels[id=9aihub-primary]",
        read: &["customModels", "[id=9aihub-primary]", "model"],
        strip: "",
        uses_default: true,
    },
    SlotDef {
        key: "fast",
        label: "Fast",
        description: "Optional second custom model, e.g. a cheap profile.",
        setting: "customModels[id=9aihub-fast]",
        read: &["customModels", "[id=9aihub-fast]", "model"],
        strip: "",
        uses_default: false,
    },
    SlotDef {
        key: "strong",
        label: "Strong",
        description: "Optional third custom model, e.g. hub/best.",
        setting: "customModels[id=9aihub-strong]",
        read: &["customModels", "[id=9aihub-strong]", "model"],
        strip: "",
        uses_default: false,
    },
];

/// Codex CLI top-level `model` in `~/.codex/config.toml`, sent as `model` in
/// every Responses request. Source: https://developers.openai.com/codex/config-reference
const CODEX_SLOTS: &[SlotDef] = &[SlotDef {
    key: "model",
    label: "Model",
    description: "Model Codex sends (top-level `model`); any hub/* profile or provider/model.",
    setting: "model",
    read: &["model"],
    strip: "",
    uses_default: true,
}];

pub(crate) fn slot_defs(id: &str) -> &'static [SlotDef] {
    match id {
        "claude-code" => CLAUDE_SLOTS,
        "codex" => CODEX_SLOTS,
        "opencode" => OPENCODE_SLOTS,
        "qwen-code" => QWEN_SLOTS,
        "droid" => DROID_SLOTS,
        _ => &[],
    }
}

/// Validate overrides for `id`: known slot keys only, sane model ids.
/// Empty values mean "not set" and are dropped.
fn resolve_overrides(id: &str, opts: &ConnectOptions) -> Result<BTreeMap<String, String>> {
    let slots = slot_defs(id);
    let mut out = BTreeMap::new();
    for (k, v) in &opts.model_overrides {
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        if !slots.iter().any(|s| s.key == k) {
            let known: Vec<_> = slots.iter().map(|s| s.key).collect();
            return Err(ConnectError::Invalid(if known.is_empty() {
                format!("{id} has no model settings to map")
            } else {
                format!(
                    "unknown model setting `{k}` for {id} (expected one of: {})",
                    known.join(", ")
                )
            }));
        }
        if v.len() > 200
            || v.chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\')
        {
            return Err(ConnectError::Invalid(format!(
                "invalid model id for `{k}`: {v:?}"
            )));
        }
        out.insert(k.clone(), v.to_string());
    }
    Ok(out)
}

// ------------------------------------------------------------ settings ----

/// Claude Code reads `env` from `~/.claude/settings.json`; `ANTHROPIC_BASE_URL`
/// is the gateway root (Claude Code appends `/v1/messages`) and
/// `ANTHROPIC_AUTH_TOKEN` is sent as `Authorization: Bearer`, which also takes
/// precedence over a saved claude.ai login. Without overrides we do NOT set
/// any model variable: Claude Code keeps sending its own `claude-*` names and
/// the hub routes them. Each override sets one documented model env var.
/// Sources: https://code.claude.com/docs/en/llm-gateway-connect ,
/// https://code.claude.com/docs/en/model-config
fn claude_settings_list(hub: &HubEndpoint, ov: &BTreeMap<String, String>) -> Vec<Setting> {
    let mut v = vec![
        Setting {
            path: kp(&["env", "ANTHROPIC_BASE_URL"]),
            value: json!(hub_root(&hub.base_url)),
        },
        Setting {
            path: kp(&["env", "ANTHROPIC_AUTH_TOKEN"]),
            value: json!(hub.api_key),
        },
    ];
    for s in CLAUDE_SLOTS {
        if let Some(m) = ov.get(s.key) {
            v.push(Setting {
                path: kp(s.read),
                value: json!(m),
            });
        }
    }
    v
}

/// Codex CLI `~/.codex/config.toml`: a `[model_providers.<id>]` table plus
/// top-level `model_provider` / `model`. `wire_api = "responses"` is the only
/// supported value (Codex calls `<base_url>/responses`, served by 9AIHub's
/// `/v1/responses`); `experimental_bearer_token` inlines the (local-only) key
/// so no shell export of an `env_key` variable is needed.
/// Sources: https://developers.openai.com/codex/config-advanced ,
/// https://developers.openai.com/codex/config-reference ,
/// https://github.com/openai/codex/blob/main/codex-rs/model-provider-info/src/lib.rs
/// (`ModelProviderInfo::experimental_bearer_token`, `WireApi`)
fn codex_settings_list(hub: &HubEndpoint, ov: &BTreeMap<String, String>) -> Vec<Setting> {
    let model = ov.get("model").unwrap_or(&hub.default_model);
    vec![
        Setting {
            path: kp(&["model_provider"]),
            value: json!(PROVIDER_ID),
        },
        Setting {
            path: kp(&["model"]),
            value: json!(model),
        },
        Setting {
            path: kp(&["model_providers", PROVIDER_ID]),
            value: json!({
                "name": "9AIHub",
                "base_url": openai_base(hub),
                "wire_api": "responses",
                "experimental_bearer_token": hub.api_key,
            }),
        },
    ]
}

/// OpenCode: custom provider via the AI SDK OpenAI-compatible package.
/// We write the V1 shape (`provider.<id>.npm/options/models`), which OpenCode
/// V2 still reads ("The V1 config format remains supported"), plus `model`
/// and, when mapped, `small_model`.
/// Sources: https://opencode.ai/v1/docs/providers ,
/// https://opencode.ai/v1/docs/config , https://opencode.ai/docs/migrate-v1
fn opencode_settings_list(hub: &HubEndpoint, ov: &BTreeMap<String, String>) -> Vec<Setting> {
    let main = ov.get("model").unwrap_or(&hub.default_model).clone();
    let small = ov.get("small_model").cloned();
    let mut models = serde_json::Map::new();
    for m in std::iter::once(&main).chain(small.as_ref()) {
        models.insert(m.clone(), json!({ "name": format!("9AIHub {m}") }));
    }
    let mut v = vec![
        Setting {
            path: kp(&["provider", PROVIDER_ID]),
            value: json!({
                "npm": "@ai-sdk/openai-compatible",
                "name": "9AIHub",
                "options": { "baseURL": openai_base(hub), "apiKey": hub.api_key },
                "models": models,
            }),
        },
        Setting {
            path: kp(&["model"]),
            value: json!(format!("{PROVIDER_ID}/{main}")),
        },
    ];
    if let Some(s) = small {
        v.push(Setting {
            path: kp(&["small_model"]),
            value: json!(format!("{PROVIDER_ID}/{s}")),
        });
    }
    v
}

/// Name of the env var (inside Qwen Code's own `settings.json` `env` block)
/// that holds the hub key; `envKey` points at it.
pub const QWEN_KEY_VAR: &str = "NINEAIHUB_PROXY_KEY";

/// Qwen Code `~/.qwen/settings.json`: an entry in `modelProviders.openai`
/// (`id`, `name`, `baseUrl` = API root without `/chat/completions`, `envKey`),
/// the key in the settings `env` block (lowest-priority key storage),
/// `security.auth.selectedType = "openai"` and `model.name`.
/// Sources: https://qwenlm.github.io/qwen-code-docs/en/users/configuration/model-providers/ ,
/// https://qwenlm.github.io/qwen-code-docs/en/users/configuration/auth/
fn qwen_settings_list(hub: &HubEndpoint, ov: &BTreeMap<String, String>) -> Vec<Setting> {
    let model = ov.get("model").unwrap_or(&hub.default_model).clone();
    vec![
        Setting {
            path: kp(&["security", "auth", "selectedType"]),
            value: json!("openai"),
        },
        Setting {
            path: kp(&["env", QWEN_KEY_VAR]),
            value: json!(hub.api_key),
        },
        Setting {
            path: vec![
                "modelProviders".into(),
                "openai".into(),
                select("id", &model),
            ],
            value: json!({
                "id": model,
                "name": format!("9AIHub {model}"),
                "baseUrl": openai_base(hub),
                "envKey": QWEN_KEY_VAR,
            }),
        },
        Setting {
            path: kp(&["model", "name"]),
            value: json!(model),
        },
    ]
}

/// Factory Droid `~/.factory/settings.json` `customModels` entries
/// (`model`, `displayName`, `baseUrl`, `apiKey`, `provider`, optional `id`).
/// `provider: "anthropic"` talks Anthropic Messages to the hub root.
/// Source: https://docs.factory.ai/model-independence/byok
fn droid_settings_list(hub: &HubEndpoint, ov: &BTreeMap<String, String>) -> Vec<Setting> {
    DROID_SLOTS
        .iter()
        .filter_map(|s| {
            let model = match ov.get(s.key) {
                Some(m) => m.clone(),
                None if s.uses_default => hub.default_model.clone(),
                None => return None,
            };
            let id = format!("9aihub-{}", s.key);
            Some(Setting {
                path: vec!["customModels".into(), select("id", &id)],
                value: json!({
                    "id": id,
                    "model": model,
                    "displayName": format!("9AIHub · {model}"),
                    "provider": "anthropic",
                    "baseUrl": hub_root(&hub.base_url),
                    "apiKey": hub.api_key,
                }),
            })
        })
        .collect()
}

/// DeepSeek Harness `$DSH_HOME/.env`. Its DeepSeek route (`deepseek-official`)
/// takes its base URL from `$DEEPSEEK_BASE_URL` (a Messages root; it appends
/// `/v1/messages`) and its key from `DEEPSEEK_API_KEY` (sent as `x-api-key`).
/// dsh has no model variable: it keeps sending `deepseek-flash` /
/// `deepseek-v4-pro`, which the router resolves (or a hub `model_map` maps).
/// Sources: https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/llm/llm-deepseek/README.md ,
/// https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/boot/app-boot/README.md ,
/// https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/credentials/credentials-local/README.md
fn dsh_settings_list(hub: &HubEndpoint) -> Vec<Setting> {
    vec![
        Setting {
            path: kp(&["DEEPSEEK_BASE_URL"]),
            value: json!(hub_root(&hub.base_url)),
        },
        Setting {
            path: kp(&["DEEPSEEK_API_KEY"]),
            value: json!(hub.api_key),
        },
    ]
}

/// A key saved on dsh's Models page lives under `refs` in
/// `$DSH_HOME/.credentials.yaml` and outranks every environment layer.
fn dsh_has_saved_key(env: &Env) -> bool {
    fsutil::read_opt(&dsh_home(env).join(".credentials.yaml"))
        .ok()
        .flatten()
        .is_some_and(|t| {
            t.lines()
                .any(|l| l.trim_start().starts_with("DEEPSEEK_API_KEY:"))
        })
}

// ------------------------------------------------------------ auto set ----

/// Auto-configurable target: file, format and desired settings.
struct Auto {
    file: PathBuf,
    format: Format,
    settings: Vec<Setting>,
}

fn auto_target(
    env: &Env,
    id: &str,
    hub: &HubEndpoint,
    ov: &BTreeMap<String, String>,
) -> Option<Auto> {
    let json_auto = |file: PathBuf, settings: Vec<Setting>| Auto {
        file,
        format: Format::Json,
        settings,
    };
    match id {
        "claude-code" => Some(json_auto(
            claude_settings(env),
            claude_settings_list(hub, ov),
        )),
        "codex" => Some(codex_auto(env, hub, ov)),
        "opencode" => Some(json_auto(
            opencode_config(env),
            opencode_settings_list(hub, ov),
        )),
        "qwen-code" => Some(json_auto(qwen_settings(env), qwen_settings_list(hub, ov))),
        "droid" => Some(json_auto(droid_settings(env), droid_settings_list(hub, ov))),
        "deepseek-harness" => Some(Auto {
            file: dsh_env_file(env),
            format: Format::Dotenv,
            settings: dsh_settings_list(hub),
        }),
        _ => None,
    }
}

fn codex_auto(env: &Env, hub: &HubEndpoint, ov: &BTreeMap<String, String>) -> Auto {
    Auto {
        file: codex_config(env),
        format: Format::Toml,
        settings: codex_settings_list(hub, ov),
    }
}

/// File + format for disconnect (no hub needed).
fn auto_file(env: &Env, id: &str) -> Option<(PathBuf, Format)> {
    match id {
        "claude-code" => Some((claude_settings(env), Format::Json)),
        "codex" => Some((codex_config(env), Format::Toml)),
        "opencode" => Some((opencode_config(env), Format::Json)),
        "qwen-code" => Some((qwen_settings(env), Format::Json)),
        "droid" => Some((droid_settings(env), Format::Json)),
        "deepseek-harness" => Some((dsh_env_file(env), Format::Dotenv)),
        _ => None,
    }
}

/// Settings rendered as a JSON document, for copy-paste instructions.
fn json_snippet(settings: &[Setting]) -> String {
    let mut d = match JsonDoc::parse("", "<snippet>") {
        Ok(d) => d,
        Err(_) => return String::new(),
    };
    let mut st = State::default();
    if doc::apply(&mut d, "<snippet>", settings, &mut st).is_err() {
        return String::new();
    }
    d.render().trim_end().to_string()
}

// -------------------------------------------------------- instructions ----

fn instructions(id: &str, hub: &HubEndpoint, ov: &BTreeMap<String, String>) -> String {
    let base = openai_base(hub);
    let root = hub_root(&hub.base_url);
    let key = &hub.api_key;
    let model = &hub.default_model;
    match id {
        "claude-code" => format!(
            "Run `9aihub connect claude-code`, or merge this into ~/.claude/settings.json:\n{}\n\
             Then restart `claude` and check `/status` shows the Anthropic base URL {root}. \
             Without model mappings Claude Code keeps its own claude-* model names and 9AIHub routes \
             them; a mapping makes that tier (opus / sonnet / haiku) request the 9AIHub model you chose. \
             (Docs: https://code.claude.com/docs/en/llm-gateway-connect , \
             https://code.claude.com/docs/en/model-config)",
            json_snippet(&claude_settings_list(hub, ov))
        ),
        "codex" => format!(
            "Run `9aihub connect codex`, or add this to ~/.codex/config.toml (top-level keys above \
             the first [table]):\n\
             model_provider = \"{id}\"\nmodel = \"{codex_model}\"\n\n[model_providers.{id}]\nname = \"9AIHub\"\n\
             base_url = \"{base}\"\nwire_api = \"responses\"\nexperimental_bearer_token = \"{key}\"\n\
             Codex talks to 9AIHub over the OpenAI Responses API (/v1/responses) and 9AIHub routes \
             each request to any provider. Restart `codex` afterwards. \
             (Docs: https://developers.openai.com/codex/config-advanced , \
             https://developers.openai.com/codex/config-reference)",
            id = PROVIDER_ID,
            codex_model = ov.get("model").unwrap_or(model),
        ),
        "opencode" => format!(
            "Run `9aihub connect opencode`, or merge this into ~/.config/opencode/opencode.json:\n{}\n\
             (Docs: https://opencode.ai/v1/docs/providers)",
            json_snippet(&opencode_settings_list(hub, ov))
        ),
        "qwen-code" => format!(
            "Run `9aihub connect qwen-code`, or merge this into ~/.qwen/settings.json:\n{}\n\
             Then restart `qwen`; `/model` lists the 9AIHub entry. \
             (Docs: https://qwenlm.github.io/qwen-code-docs/en/users/configuration/model-providers/)",
            json_snippet(&qwen_settings_list(hub, ov))
        ),
        "droid" => format!(
            "Run `9aihub connect droid`, or add these entries to the customModels array in \
             ~/.factory/settings.json:\n{}\n\
             Then pick “9AIHub · …” with `/model` in droid. \
             (Docs: https://docs.factory.ai/model-independence/byok)",
            json_snippet(&droid_settings_list(hub, ov))
        ),
        "deepseek-harness" => format!(
            "Run `9aihub connect deepseek-harness` (or `9aihub connect dsh`), or add these lines to \
             ~/.dsh/.env ($DSH_HOME/.env if you set DSH_HOME):\n\
             DEEPSEEK_BASE_URL={root}\nDEEPSEEK_API_KEY={key}\n\
             Then restart `dsh web` or the desktop app. dsh's DeepSeek route sends Anthropic Messages \
             to {root}/v1/messages and keeps its own model names (deepseek-flash, deepseek-v4-pro); \
             9AIHub routes them, or add a model_map such as \"deepseek-*\" = \"hub/best\". A key saved on \
             dsh's Settings → Models page or an exported DEEPSEEK_API_KEY wins over this file: clear it \
             (Clear API key) or unset it. DeepSeek account sign-in does not work while connected. \
             (Docs: https://github.com/deepseek-ai/deepseek-harness/blob/main/packages/llm/llm-deepseek/README.md)"
        ),
        "cline" => format!(
            "In Cline, open Settings (gear icon) and set:\n\
             - API Provider: OpenAI Compatible\n\
             - Base URL: {base}\n\
             - API Key: {key}\n\
             - Model ID: {model}  (or any hub/* profile, or a concrete model name)\n\
             Cline keeps these in VS Code's storage, so 9AIHub cannot set them for you. \
             To disconnect, switch the API Provider back. \
             (Docs: https://docs.cline.bot/provider-config/openai-compatible)"
        ),
        "kilo-code" => format!(
            "In Kilo Code, open Settings → Providers → Custom provider and set:\n\
             - Provider ID: 9aihub\n\
             - Display name: 9AIHub\n\
             - Provider API: OpenAI Compatible\n\
             - Base URL: {base}\n\
             - API key: {key}\n\
             - Models: {model}  (add more: any hub/* profile or provider/model)\n\
             Kilo Code keeps these in its own settings, so 9AIHub cannot set them for you. \
             (Docs: https://kilo.ai/docs/providers/openai-compatible)"
        ),
        "roo-code" => format!(
            "In Roo Code, open Settings (gear icon) and set:\n\
             - API Provider: OpenAI Compatible\n\
             - Base URL: {base}\n\
             - API Key: {key}\n\
             - Model: {model}  (or any hub/* profile, or provider/model)\n\
             Roo Code keeps these in VS Code's storage, so 9AIHub cannot set them for you. \
             (Docs: https://docs.roocode.com/providers/openai-compatible)"
        ),
        "continue" => format!(
            "Add this model to ~/.continue/config.yaml (if the file already exists, add only the \
             entry under `models:`):\n\
             name: 9AIHub\nversion: 1.0.0\nschema: v1\nmodels:\n  - name: 9AIHub {model}\n    provider: openai\n    \
             model: {model}\n    apiBase: {base}\n    apiKey: {key}\n    roles:\n      - chat\n      - edit\n      - apply\n\
             Repeat the entry for other hub/* profiles. Continue reloads the file on save. \
             (Docs: https://docs.continue.dev/customize/model-providers/top-level/openai)"
        ),
        "zed" => format!(
            "Add this to Zed's settings.json (Zed: Open Settings):\n\
             \"language_models\": {{\n  \"openai_compatible\": {{\n    \"9AIHub\": {{\n      \
             \"api_url\": \"{base}\",\n      \"available_models\": [\n        \
             {{ \"name\": \"{model}\", \"display_name\": \"9AIHub {model}\", \"max_tokens\": 128000 }}\n      \
             ]\n    }}\n  }}\n}}\n\
             Then open the Agent Panel settings, find the 9AIHub provider and paste the API key \
             {key} (Zed keeps keys in the system keychain, not in settings.json). \
             (Docs: https://zed.dev/docs/ai/use-api-access)"
        ),
        "crush" => format!(
            "Add to ~/.config/crush/crushrc:\n\
             provider add 9aihub --type completions --base-url \"{base}\" --api-key \"{key}\"\n\
             model add 9aihub/{model} --name \"9AIHub {model}\" --context-window 128000 --default-max-tokens 8192\n\
             Then press ctrl+l in crush and pick the 9AIHub model. \
             (Docs: https://github.com/charmbracelet/crush#custom-providers)"
        ),
        "goose" => format!(
            "Run `goose configure` → Configure Providers → OpenAI and enter:\n\
             - OPENAI_API_KEY: {key}\n\
             - OPENAI_HOST: {root}\n\
             - base path: v1/chat/completions (the default)\n\
             - model: {model}\n\
             Or start goose with GOOSE_PROVIDER=openai GOOSE_MODEL={model} OPENAI_HOST={root} \
             OPENAI_API_KEY={key}. \
             (Docs: https://block.github.io/goose/docs/getting-started/providers)"
        ),
        "aider" => format!(
            "Put this in ~/.aider.conf.yml (or your repo's .aider.conf.yml):\n\
             openai-api-base: {base}\nopenai-api-key: {key}\nmodel: openai/{model}\n\
             Or: export OPENAI_API_BASE={base} OPENAI_API_KEY={key}; aider --model openai/{model}\n\
             The openai/ prefix tells aider the endpoint is OpenAI-compatible. \
             (Docs: https://aider.chat/docs/llms/openai-compat.html , https://aider.chat/docs/config/aider_conf.html)"
        ),
        _ => format!(
            "Cursor is not supported in 9AIHub v0.1. Cursor sends requests for custom models \
             (\"Override OpenAI Base URL\") from Cursor's own servers, not from your computer, so \
             this hub at {base} is not reachable from Cursor.\n\
             Exposing 9AIHub to the internet (a tunnel or a public address) is not supported and not \
             recommended: only the /v1 proxy key would be exposed (the admin API stays local), but \
             anyone who obtains that key can spend your provider credits, and abuse or runaway costs \
             are hard to notice.\n\
             Use Cline, OpenCode or Claude Code instead: they call 9AIHub directly from your machine \
             (`9aihub connect cline`, `9aihub connect opencode`, `9aihub connect claude-code`)."
        ),
    }
}

fn manual_disconnect_hint(id: &str) -> &'static str {
    match id {
        "cline" | "roo-code" => "in its settings, switch the API Provider back to your previous provider",
        "kilo-code" => "remove the 9aihub custom provider in Kilo Code's settings",
        "continue" => "remove the 9AIHub entries from ~/.continue/config.yaml",
        "zed" => "remove the \"9AIHub\" entry under language_models.openai_compatible in Zed's settings.json",
        "crush" => "remove the `provider add 9aihub` and `model add 9aihub/…` lines from ~/.config/crush/crushrc",
        "goose" => "run `goose configure` and choose your previous provider",
        "aider" => "remove the openai-api-base / openai-api-key lines from .aider.conf.yml",
        "cursor" => "in Cursor Settings -> Models, turn off \"Override OpenAI Base URL\" and remove the custom model",
        _ => "remove the `model_provider = \"9aihub\"` line and the [model_providers.9aihub] table from ~/.codex/config.toml",
    }
}

// ----------------------------------------------------------- detection ----

fn ext_dirs(env: &Env) -> [PathBuf; 2] {
    [
        env.home.join(".vscode").join("extensions"),
        env.home.join(".cursor").join("extensions"),
    ]
}

fn has_extension(env: &Env, prefix: &str) -> bool {
    ext_dirs(env).iter().any(|d| dir_has_prefix(d, prefix))
}

fn detected(env: &Env, id: &str) -> bool {
    let h = &env.home;
    let cfg = h.join(".config");
    match id {
        "claude-code" => {
            h.join(".claude").is_dir()
                || h.join(".claude.json").is_file()
                || env.find_binary("claude").is_some()
        }
        "codex" => h.join(".codex").is_dir() || env.find_binary("codex").is_some(),
        "opencode" => {
            opencode_dir(env).is_dir()
                || h.join(".local").join("share").join("opencode").is_dir()
                || env.find_binary("opencode").is_some()
        }
        "qwen-code" => h.join(".qwen").is_dir() || env.find_binary("qwen").is_some(),
        "droid" => h.join(".factory").is_dir() || env.find_binary("droid").is_some(),
        "deepseek-harness" => dsh_home(env).is_dir() || env.find_binary("dsh").is_some(),
        "cline" => h.join(".cline").is_dir() || has_extension(env, "saoudrizwan.claude-dev"),
        "kilo-code" => {
            has_extension(env, "kilocode.kilo-code") || env.find_binary("kilo").is_some()
        }
        "roo-code" => has_extension(env, "rooveterinaryinc.roo-cline"),
        "continue" => h.join(".continue").is_dir() || has_extension(env, "continue.continue"),
        "zed" => {
            cfg.join("zed").is_dir()
                || env.find_binary("zed").is_some()
                || env.find_binary("zeditor").is_some()
        }
        "crush" => cfg.join("crush").is_dir() || env.find_binary("crush").is_some(),
        "goose" => cfg.join("goose").is_dir() || env.find_binary("goose").is_some(),
        "aider" => h.join(".aider.conf.yml").is_file() || env.find_binary("aider").is_some(),
        "cursor" => h.join(".cursor").is_dir() || env.find_binary("cursor").is_some(),
        _ => false,
    }
}

/// Config files of manual clients that we can read (never write) to tell
/// whether the user already pasted the hub URL.
fn manual_config_files(env: &Env, id: &str) -> Vec<PathBuf> {
    let cfg = env.home.join(".config");
    match id {
        "continue" => vec![env.home.join(".continue").join("config.yaml")],
        "zed" => vec![cfg.join("zed").join("settings.json")],
        "crush" => vec![
            cfg.join("crush").join("crushrc"),
            cfg.join("crush").join("crush.json"),
        ],
        "goose" => vec![cfg.join("goose").join("config.yaml")],
        "aider" => vec![env.home.join(".aider.conf.yml")],
        _ => Vec::new(),
    }
}

/// `host:port` spellings of this hub that a config file may contain.
fn hub_authorities(hub: &HubEndpoint) -> Vec<String> {
    let root = hub_root(&hub.base_url);
    let auth = root
        .split_once("://")
        .map_or(root.as_str(), |(_, a)| a)
        .to_ascii_lowercase();
    let mut v = vec![auth.clone()];
    if let Some(port) = auth.strip_prefix("127.0.0.1:") {
        v.push(format!("localhost:{port}"));
    }
    v
}

fn file_mentions_hub(file: &Path, hub: &HubEndpoint) -> bool {
    let Ok(Some(text)) = fsutil::read_opt(file) else {
        return false;
    };
    let text = text.to_ascii_lowercase();
    hub_authorities(hub)
        .iter()
        .any(|a| text.contains(a.as_str()))
}

fn connected(env: &Env, id: &str, hub: &HubEndpoint) -> bool {
    let check = |file: PathBuf, format: Format, path: &[&str]| -> bool {
        load_doc(format, &file)
            .and_then(|d| d.get_str(&kp(path)))
            .is_some_and(|u| points_to_hub(&u, hub))
    };
    match id {
        "claude-code" => check(
            claude_settings(env),
            Format::Json,
            &["env", "ANTHROPIC_BASE_URL"],
        ),
        "codex" => {
            let file = codex_config(env);
            load_doc(Format::Toml, &file)
                .and_then(|d| d.get_str(&kp(&["model_provider"])))
                .is_some_and(|p| p == PROVIDER_ID)
                && check(
                    file,
                    Format::Toml,
                    &["model_providers", PROVIDER_ID, "base_url"],
                )
        }
        "opencode" => check(
            opencode_config(env),
            Format::Json,
            &["provider", PROVIDER_ID, "options", "baseURL"],
        ),
        "qwen-code" => {
            let Some(d) = load_doc(Format::Json, &qwen_settings(env)) else {
                return false;
            };
            d.get_str(&kp(&["model", "name"])).is_some_and(|m| {
                d.get_str(&[
                    "modelProviders".into(),
                    "openai".into(),
                    select("id", &m),
                    "baseUrl".into(),
                ])
                .is_some_and(|u| points_to_hub(&u, hub))
            })
        }
        "droid" => check(
            droid_settings(env),
            Format::Json,
            &["customModels", "[id=9aihub-primary]", "baseUrl"],
        ),
        "deepseek-harness" => check(dsh_env_file(env), Format::Dotenv, &["DEEPSEEK_BASE_URL"]),
        // Cline/Kilo/Roo/Cursor keep settings in app storage we do not read.
        other => manual_config_files(env, other)
            .iter()
            .any(|f| file_mentions_hub(f, hub)),
    }
}

pub fn info(env: &Env, id: &str, hub: &HubEndpoint) -> Option<ClientInfo> {
    let d = def(id)?;
    let auto = auto_file(env, id);
    let config_path = auto
        .as_ref()
        .map(|(f, _)| f.clone())
        .or_else(|| manual_config_files(env, id).into_iter().next());
    Some(ClientInfo {
        id: id.to_string(),
        name: d.name.to_string(),
        detected: detected(env, id),
        connected: connected(env, id, hub),
        mode: if auto.is_some() { "auto" } else { "manual" }.to_string(),
        config_path: config_path.map(|p| p.display().to_string()),
        instructions: instructions(id, hub, &BTreeMap::new()),
        description: d.description.to_string(),
        docs_url: d.docs.to_string(),
        mappable: !slot_defs(id).is_empty(),
    })
}

/// Full view of one client: info plus its model settings and their current
/// values (read from the client's own config).
pub fn details(env: &Env, id: &str, hub: &HubEndpoint) -> Result<ClientDetails> {
    let mut info = info(env, id, hub).ok_or_else(|| ConnectError::UnknownClient(id.to_string()))?;
    let d = def(id).ok_or_else(|| ConnectError::UnknownClient(id.to_string()))?;
    let file = auto_file(env, id);
    let doc = file.as_ref().and_then(|(f, fmt)| load_doc(*fmt, f));
    let state = file
        .as_ref()
        .and_then(|(f, _)| doc::State::load(f).ok().flatten());
    let mut current = BTreeMap::new();
    let slots: Vec<ModelSlot> = slot_defs(id)
        .iter()
        .map(|s| {
            let path = kp(s.read);
            let raw = doc.as_ref().and_then(|d| d.get_str(&path));
            let value = raw.map(|v| v.strip_prefix(s.strip).map(str::to_string).unwrap_or(v));
            // Droid reads the model inside the entry we manage; others the key itself.
            let managed = state.as_ref().is_some_and(|st| {
                st.entries
                    .iter()
                    .any(|e| path.starts_with(&e.path) && !e.path.is_empty())
            });
            if info.connected && managed {
                if let Some(v) = &value {
                    current.insert(s.key.to_string(), v.clone());
                }
            }
            ModelSlot {
                key: s.key.to_string(),
                label: s.label.to_string(),
                description: s.description.to_string(),
                setting: s.setting.to_string(),
                default: s.uses_default.then(|| hub.default_model.clone()),
                value,
                managed,
            }
        })
        .collect();
    // Instructions reflect the mapping that is applied now.
    info.instructions = instructions(id, hub, &current);
    Ok(ClientDetails {
        info,
        protocol: d.protocol.as_str().to_string(),
        endpoint: match d.protocol {
            Protocol::Anthropic => hub_root(&hub.base_url),
            Protocol::OpenAi => openai_base(hub),
        },
        slots,
        model_overrides: current,
    })
}

/// Copy-paste instructions for `id` with `opts` applied (nothing is written).
pub fn preview(id: &str, hub: &HubEndpoint, opts: &ConnectOptions) -> Result<String> {
    def(id).ok_or_else(|| ConnectError::UnknownClient(id.to_string()))?;
    let ov = resolve_overrides(id, opts)?;
    Ok(instructions(id, hub, &ov))
}

// ------------------------------------------------------ connect/revert ----

pub fn connect(
    env: &Env,
    id: &str,
    hub: &HubEndpoint,
    opts: &ConnectOptions,
) -> Result<ConnectReport> {
    let name = display_name(id).ok_or_else(|| ConnectError::UnknownClient(id.to_string()))?;
    let ov = resolve_overrides(id, opts)?;
    let Some(target) = auto_target(env, id, hub, &ov) else {
        return Err(ConnectError::Manual(
            name.to_string(),
            instructions(id, hub, &ov),
        ));
    };
    let mut report = apply_to_file(id, &target)?;
    let file = target.file.display();
    let mapped = if ov.is_empty() {
        String::new()
    } else {
        format!(
            " Model mapping: {}.",
            ov.iter()
                .map(|(k, v)| format!("{k} → {v}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    report.message = match id {
        "claude-code" => {
            let mut m = format!(
                "Claude Code now uses 9AIHub at {} (env in {file}).{mapped} Restart running `claude` sessions; \
                 `/status` should show the 9AIHub base URL. Revert with `9aihub disconnect claude-code`.",
                hub_root(&hub.base_url)
            );
            let has_api_key = load_doc(Format::Json, &target.file)
                .is_some_and(|d| d.exists(&kp(&["env", "ANTHROPIC_API_KEY"])));
            if has_api_key {
                m.push_str(
                    " Note: env.ANTHROPIC_API_KEY is also set in that file; Claude Code may warn about \
                     two credentials -- remove it if requests fail with 401.",
                );
            }
            m
        }
        "codex" => format!(
            "Codex CLI now uses 9AIHub provider \"{PROVIDER_ID}\" with model {} over the Responses API \
             ({file}).{mapped} Restart running `codex` sessions. Revert with `9aihub disconnect codex`.",
            ov.get("model").unwrap_or(&hub.default_model)
        ),
        "opencode" => format!(
            "OpenCode now has provider \"{PROVIDER_ID}\" and default model {PROVIDER_ID}/{} ({file}).{mapped} \
             Revert with `9aihub disconnect opencode`.",
            ov.get("model").unwrap_or(&hub.default_model)
        ),
        "deepseek-harness" => {
            let mut m = format!(
                "DeepSeek Harness now uses 9AIHub at {} (DEEPSEEK_BASE_URL and DEEPSEEK_API_KEY in {file}). \
                 Restart `dsh web` or the desktop app. Revert with `9aihub disconnect deepseek-harness`.",
                hub_root(&hub.base_url)
            );
            if dsh_has_saved_key(env) {
                m.push_str(
                    " Note: a DEEPSEEK_API_KEY is saved in ~/.dsh/.credentials.yaml and wins over .env; \
                     clear it on dsh's Settings → Models page (Clear API key) or requests fail with 401.",
                );
            }
            m
        }
        _ => format!("{name} now uses 9AIHub ({file}).{mapped} Revert with `9aihub disconnect {id}`."),
    };
    if report.changed_files.is_empty() {
        report.message = format!(
            "{name} is already connected to 9AIHub; nothing changed. {}",
            report.message
        );
    }
    Ok(report)
}

pub fn disconnect(env: &Env, id: &str) -> Result<ConnectReport> {
    let name = display_name(id).ok_or_else(|| ConnectError::UnknownClient(id.to_string()))?;
    let Some((file, format)) = auto_file(env, id) else {
        return Err(ConnectError::Manual(
            name.to_string(),
            format!("To disconnect, {}.", manual_disconnect_hint(id)),
        ));
    };
    let mut report = revert_file(id, &file, format)?;
    report.message = if report.changed_files.is_empty() {
        format!("{name} was not connected by 9AIHub; nothing changed.")
    } else {
        format!(
            "{name} no longer uses 9AIHub; previous settings restored in {}.",
            file.display()
        )
    };
    Ok(report)
}

fn apply_to_file(id: &str, target: &Auto) -> Result<ConnectReport> {
    let file = &target.file;
    let original = fsutil::read_opt(file)?;
    // Parse first: an unreadable user file is never touched.
    let mut d = parse_doc(target.format, original.as_deref().unwrap_or(""), file)?;
    let prev_state = doc::State::load(file)?;
    let mut state = prev_state.clone().unwrap_or_else(|| State {
        version: 1,
        client: id.to_string(),
        ..State::default()
    });
    // A re-connect with fewer model overrides undoes the dropped ones first.
    doc::prune_stale(d.as_mut(), &target.settings, &mut state)?;
    doc::apply(
        d.as_mut(),
        &file.display().to_string(),
        &target.settings,
        &mut state,
    )?;
    let rendered = d.render();

    let mut report = ConnectReport {
        client: id.to_string(),
        ..ConnectReport::default()
    };
    let file_changed = original.as_deref() != Some(rendered.as_str());
    if prev_state.as_ref() != Some(&state) {
        state.save(file)?;
    }
    if file_changed {
        if let Some(bak) = fsutil::backup_once(file)? {
            report.backups.push(bak.display().to_string());
        }
        fsutil::write_atomic(file, &rendered)?;
        report.changed_files.push(file.display().to_string());
    }
    Ok(report)
}

fn revert_file(id: &str, file: &Path, format: Format) -> Result<ConnectReport> {
    let mut report = ConnectReport {
        client: id.to_string(),
        ..ConnectReport::default()
    };
    let Some(state) = doc::State::load(file)? else {
        return Ok(report);
    };
    let state_file = fsutil::state_path(file);
    let Some(original) = fsutil::read_opt(file)? else {
        // Config file is gone: nothing of ours left to remove.
        std::fs::remove_file(&state_file)?;
        return Ok(report);
    };
    let mut d = parse_doc(format, &original, file)?;
    doc::revert(d.as_mut(), &state)?;
    let rendered = d.render();
    if rendered != original {
        if let Some(bak) = fsutil::backup_once(file)? {
            report.backups.push(bak.display().to_string());
        }
        fsutil::write_atomic(file, &rendered)?;
        report.changed_files.push(file.display().to_string());
    }
    std::fs::remove_file(&state_file)?;
    // Report the state removal so callers can see we cleaned up.
    if report.changed_files.is_empty() {
        report.changed_files.push(state_file.display().to_string());
    }
    Ok(report)
}

#[cfg(test)]
mod tests;
