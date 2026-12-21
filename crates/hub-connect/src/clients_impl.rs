//! Per-client knowledge: where each tool keeps its config, what 9AIHub writes
//! there, and the manual instructions shown in the UI.

use crate::doc::{self, kp, ConfigDoc, JsonDoc, Setting, State, TomlDoc};
use crate::fsutil;
use crate::{ClientInfo, ConnectError, ConnectReport, Env, HubEndpoint, Result};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Our provider id inside client configs (Codex, OpenCode).
pub const PROVIDER_ID: &str = "9aihub";

/// Codex CLI only speaks the OpenAI Responses API to custom providers
/// (`wire_api = "responses"` is the only supported value; Chat Completions
/// support was removed in Feb 2026). The 9AIHub MVP serves `/v1/chat/completions`
/// and `/v1/messages`, not `/v1/responses`, so Codex stays manual until v0.2.
/// The writer below is implemented and tested so flipping this is trivial.
pub const CODEX_AUTO: bool = false;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Json,
    Toml,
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

fn dir_has_prefix(dir: &Path, prefix: &str) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(prefix))
        })
        .unwrap_or(false)
}

// ------------------------------------------------------------ settings ----

/// Claude Code reads `env` from `~/.claude/settings.json`; `ANTHROPIC_BASE_URL`
/// is the gateway root (Claude Code appends `/v1/messages`) and
/// `ANTHROPIC_AUTH_TOKEN` is sent as `Authorization: Bearer`, which also takes
/// precedence over a saved claude.ai login. We deliberately do NOT override
/// `ANTHROPIC_MODEL`: Claude Code keeps sending its own `claude-*` names and the
/// hub routes them.
/// Source: https://code.claude.com/docs/en/llm-gateway-connect
fn claude_settings_list(hub: &HubEndpoint) -> Vec<Setting> {
    vec![
        Setting {
            path: kp(&["env", "ANTHROPIC_BASE_URL"]),
            value: json!(hub_root(&hub.base_url)),
        },
        Setting {
            path: kp(&["env", "ANTHROPIC_AUTH_TOKEN"]),
            value: json!(hub.api_key),
        },
    ]
}

/// Codex CLI `~/.codex/config.toml`: a `[model_providers.<id>]` table plus
/// top-level `model_provider` / `model`. `wire_api = "responses"` is the only
/// supported value; `experimental_bearer_token` inlines the (local-only) key so
/// no shell export is needed.
/// Sources: https://developers.openai.com/codex/config-advanced ,
/// https://developers.openai.com/codex/config-sample ,
/// https://learn.chatgpt.com/docs/enterprise/gateway-compatibility
fn codex_settings_list(hub: &HubEndpoint) -> Vec<Setting> {
    vec![
        Setting {
            path: kp(&["model_provider"]),
            value: json!(PROVIDER_ID),
        },
        Setting {
            path: kp(&["model"]),
            value: json!(hub.default_model),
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
/// V2 still reads ("The V1 config format remains supported").
/// Sources: https://opencode.ai/v1/docs/providers ,
/// https://opencode.ai/docs/migrate-v1
fn opencode_settings_list(hub: &HubEndpoint) -> Vec<Setting> {
    let mut models = serde_json::Map::new();
    models.insert(
        hub.default_model.clone(),
        json!({ "name": format!("9AIHub {}", hub.default_model) }),
    );
    vec![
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
            value: json!(format!("{PROVIDER_ID}/{}", hub.default_model)),
        },
    ]
}

// -------------------------------------------------------- instructions ----

fn claude_instructions(hub: &HubEndpoint) -> String {
    format!(
        "Run `9aihub connect claude-code`, or add this to ~/.claude/settings.json:\n\
         {{\n  \"env\": {{\n    \"ANTHROPIC_BASE_URL\": \"{root}\",\n    \"ANTHROPIC_AUTH_TOKEN\": \"{key}\"\n  }}\n}}\n\
         Then restart `claude` and check `/status` shows the Anthropic base URL {root}. \
         Claude Code keeps its own claude-* model names; 9AIHub routes them. \
         (Docs: https://code.claude.com/docs/en/llm-gateway-connect)",
        root = hub_root(&hub.base_url),
        key = hub.api_key
    )
}

fn codex_instructions(hub: &HubEndpoint) -> String {
    format!(
        "Codex CLI now only talks to custom providers over the OpenAI Responses API \
         (wire_api = \"responses\"; Chat Completions support was removed), and this 9AIHub \
         version serves /v1/chat/completions and /v1/messages only. Automatic Codex setup \
         arrives with /v1/responses support in 9AIHub v0.2. It will add to ~/.codex/config.toml:\n\
         model_provider = \"{id}\"\nmodel = \"{model}\"\n\n[model_providers.{id}]\nname = \"9AIHub\"\n\
         base_url = \"{base}\"\nwire_api = \"responses\"\nexperimental_bearer_token = \"{key}\"\n\
         (Docs: https://developers.openai.com/codex/config-advanced)",
        id = PROVIDER_ID,
        model = hub.default_model,
        base = openai_base(hub),
        key = hub.api_key
    )
}

fn opencode_instructions(hub: &HubEndpoint) -> String {
    format!(
        "Run `9aihub connect opencode`, or add to ~/.config/opencode/opencode.json:\n\
         {{\n  \"provider\": {{\n    \"{id}\": {{\n      \"npm\": \"@ai-sdk/openai-compatible\",\n      \"name\": \"9AIHub\",\n      \
         \"options\": {{ \"baseURL\": \"{base}\", \"apiKey\": \"{key}\" }},\n      \"models\": {{ \"{model}\": {{}} }}\n    }}\n  }},\n  \
         \"model\": \"{id}/{model}\"\n}}\n(Docs: https://opencode.ai/v1/docs/providers)",
        id = PROVIDER_ID,
        base = openai_base(hub),
        key = hub.api_key,
        model = hub.default_model
    )
}

/// Source: https://docs.cline.bot/provider-config/openai-compatible
fn cline_instructions(hub: &HubEndpoint) -> String {
    format!(
        "In Cline, open Settings (gear icon) and set:\n\
         - API Provider: OpenAI Compatible\n\
         - Base URL: {base}\n\
         - API Key: {key}\n\
         - Model ID: {model}  (or any hub/* profile, or a concrete model name)\n\
         Cline keeps these in VS Code's storage, so 9AIHub cannot set them for you. \
         To disconnect, switch the API Provider back. \
         (Docs: https://docs.cline.bot/provider-config/openai-compatible)",
        base = openai_base(hub),
        key = hub.api_key,
        model = hub.default_model
    )
}

/// Sources: https://forum.cursor.com/t/how-to-use-a-custom-openai-compatible-api-in-cursor-setup-limits-and-tips/171497 ,
/// https://ngrok.com/docs/gateway/examples/cursor-local-llm
fn cursor_instructions(hub: &HubEndpoint) -> String {
    format!(
        "In Cursor: Cursor Settings -> Models -> API Keys: paste OpenAI API Key {key}, turn on \
         \"Override OpenAI Base URL\" and enter {base}, then add a custom model named {model} and \
         select it.\n\
         Limitations: Cursor sends these requests from its own servers, so a 127.0.0.1 address is \
         not reachable from Cursor -- expose 9AIHub through a tunnel (e.g. ngrok/cloudflared, protected \
         by your sk-hub key) and use that https URL + /v1 instead. The override applies to Chat/Agent \
         only (Tab completion keeps using Cursor's models), and it is global: other OpenAI-family \
         models may also be routed to the override while it is on. Turn the override off to disconnect.",
        key = hub.api_key,
        base = openai_base(hub),
        model = hub.default_model
    )
}

// ----------------------------------------------------------- registry ----

fn display_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "claude-code" => "Claude Code",
        "codex" => "Codex CLI",
        "opencode" => "OpenCode",
        "cline" => "Cline",
        "cursor" => "Cursor",
        _ => return None,
    })
}

/// Auto-configurable target: file, format and desired settings.
struct Auto {
    file: PathBuf,
    format: Format,
    settings: Vec<Setting>,
}

fn auto_target(env: &Env, id: &str, hub: &HubEndpoint) -> Option<Auto> {
    match id {
        "claude-code" => Some(Auto {
            file: claude_settings(env),
            format: Format::Json,
            settings: claude_settings_list(hub),
        }),
        "codex" if CODEX_AUTO => Some(codex_auto(env, hub)),
        "opencode" => Some(Auto {
            file: opencode_config(env),
            format: Format::Json,
            settings: opencode_settings_list(hub),
        }),
        _ => None,
    }
}

fn codex_auto(env: &Env, hub: &HubEndpoint) -> Auto {
    Auto {
        file: codex_config(env),
        format: Format::Toml,
        settings: codex_settings_list(hub),
    }
}

/// File + format for disconnect (no hub needed).
fn auto_file(env: &Env, id: &str) -> Option<(PathBuf, Format)> {
    match id {
        "claude-code" => Some((claude_settings(env), Format::Json)),
        "codex" if CODEX_AUTO => Some((codex_config(env), Format::Toml)),
        "opencode" => Some((opencode_config(env), Format::Json)),
        _ => None,
    }
}

fn instructions(id: &str, hub: &HubEndpoint) -> String {
    match id {
        "claude-code" => claude_instructions(hub),
        "codex" => codex_instructions(hub),
        "opencode" => opencode_instructions(hub),
        "cline" => cline_instructions(hub),
        _ => cursor_instructions(hub),
    }
}

fn detected(env: &Env, id: &str) -> bool {
    let h = &env.home;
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
        "cline" => {
            h.join(".cline").is_dir()
                || dir_has_prefix(
                    &h.join(".vscode").join("extensions"),
                    "saoudrizwan.claude-dev",
                )
                || dir_has_prefix(
                    &h.join(".cursor").join("extensions"),
                    "saoudrizwan.claude-dev",
                )
        }
        "cursor" => h.join(".cursor").is_dir() || env.find_binary("cursor").is_some(),
        _ => false,
    }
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
        // Cline/Cursor keep settings in app storage we do not read.
        _ => false,
    }
}

pub fn info(env: &Env, id: &str, hub: &HubEndpoint) -> Option<ClientInfo> {
    let name = display_name(id)?;
    let auto = auto_file(env, id);
    let config_path = match id {
        "codex" => Some(codex_config(env)),
        _ => auto.as_ref().map(|(f, _)| f.clone()),
    };
    Some(ClientInfo {
        id: id.to_string(),
        name: name.to_string(),
        detected: detected(env, id),
        connected: connected(env, id, hub),
        mode: if auto.is_some() { "auto" } else { "manual" }.to_string(),
        config_path: config_path.map(|p| p.display().to_string()),
        instructions: instructions(id, hub),
    })
}

// ------------------------------------------------------ connect/revert ----

pub fn connect(env: &Env, id: &str, hub: &HubEndpoint) -> Result<ConnectReport> {
    let name = display_name(id).ok_or_else(|| ConnectError::UnknownClient(id.to_string()))?;
    let Some(target) = auto_target(env, id, hub) else {
        return Err(ConnectError::Manual(
            name.to_string(),
            instructions(id, hub),
        ));
    };
    let mut report = apply_to_file(id, &target)?;
    let file = target.file.display();
    report.message = match id {
        "claude-code" => {
            let mut m = format!(
                "Claude Code now uses 9AIHub at {} (env in {file}). Restart running `claude` sessions; \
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
        "opencode" => format!(
            "OpenCode now has provider \"{PROVIDER_ID}\" and default model {PROVIDER_ID}/{} ({file}). \
             Revert with `9aihub disconnect opencode`.",
            hub.default_model
        ),
        _ => format!("{name} now uses 9AIHub ({file}). Revert with `9aihub disconnect {id}`."),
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
        let how = match id {
            "cline" => "in Cline settings, switch the API Provider back to your previous provider",
            "cursor" => "in Cursor Settings -> Models, turn off \"Override OpenAI Base URL\" and remove the custom model",
            _ => "remove the `model_provider = \"9aihub\"` line and the [model_providers.9aihub] table from ~/.codex/config.toml",
        };
        return Err(ConnectError::Manual(
            name.to_string(),
            format!("To disconnect, {how}."),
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

/// Codex writer, kept compiled and tested while [`CODEX_AUTO`] is off.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod codex_v02 {
    use super::*;

    pub fn connect(env: &Env, hub: &HubEndpoint) -> Result<ConnectReport> {
        apply_to_file("codex", &codex_auto(env, hub))
    }

    pub fn disconnect(env: &Env) -> Result<ConnectReport> {
        revert_file("codex", &codex_config(env), Format::Toml)
    }
}

#[cfg(test)]
mod tests;
