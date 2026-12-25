use super::*;
use crate::{clients, connect, disconnect};
use pretty_assertions::assert_eq;
use std::fs;

fn hub() -> HubEndpoint {
    HubEndpoint {
        base_url: "http://127.0.0.1:31391".into(),
        api_key: "sk-hub-test123".into(),
        default_model: "hub/balanced".into(),
    }
}

fn setup() -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let env = Env::with_home(dir.path());
    (dir, env)
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn info_for(env: &Env, id: &str) -> ClientInfo {
    clients(env, &hub())
        .into_iter()
        .find(|c| c.id == id)
        .unwrap()
}

// ------------------------------------------------------------ claude ----

#[test]
fn claude_roundtrip_preserves_unrelated_keys_and_order() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    let original = r#"{
  "model": "opus",
  "permissions": {
    "allow": [
      "Bash(ls)"
    ]
  },
  "env": {
    "FOO": "bar"
  }
}
"#;
    write(&f, original);

    let r = connect(&env, "claude-code", &hub()).unwrap();
    assert_eq!(r.changed_files, vec![f.display().to_string()]);
    assert_eq!(
        r.backups,
        vec![fsutil::backup_path(&f).display().to_string()]
    );
    assert_eq!(
        fs::read_to_string(fsutil::backup_path(&f)).unwrap(),
        original
    );

    let v = read_json(&f);
    assert_eq!(v["env"]["ANTHROPIC_BASE_URL"], "http://127.0.0.1:31391");
    assert_eq!(v["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-hub-test123");
    assert_eq!(v["env"]["FOO"], "bar");
    assert_eq!(v["model"], "opus");
    assert!(v["env"].get("ANTHROPIC_MODEL").is_none());
    // key order preserved
    let text = fs::read_to_string(&f).unwrap();
    assert!(text.find("\"model\"").unwrap() < text.find("\"permissions\"").unwrap());
    assert!(text.find("\"permissions\"").unwrap() < text.find("\"env\"").unwrap());

    assert!(info_for(&env, "claude-code").connected);

    // user edits something else while connected
    let mut later = fs::read_to_string(&f).unwrap();
    later = later.replace("\"opus\"", "\"sonnet\"");
    fs::write(&f, &later).unwrap();

    let r = disconnect(&env, "claude-code").unwrap();
    assert_eq!(r.changed_files, vec![f.display().to_string()]);
    let after = fs::read_to_string(&f).unwrap();
    assert_eq!(after, original.replace("\"opus\"", "\"sonnet\""));
    assert!(!fsutil::state_path(&f).exists());
    assert!(!info_for(&env, "claude-code").connected);
}

#[test]
fn claude_creates_missing_file_and_removes_created_env_on_disconnect() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    let r = connect(&env, "claude-code", &hub()).unwrap();
    assert!(r.backups.is_empty());
    assert!(f.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    disconnect(&env, "claude-code").unwrap();
    assert_eq!(read_json(&f), serde_json::json!({}));
}

#[test]
fn claude_connect_is_idempotent() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    write(
        &f,
        "{\"env\":{\"ANTHROPIC_BASE_URL\":\"https://old.example\"}}",
    );
    connect(&env, "claude-code", &hub()).unwrap();
    let first = fs::read_to_string(&f).unwrap();
    let state1 = fs::read_to_string(fsutil::state_path(&f)).unwrap();
    let r = connect(&env, "claude-code", &hub()).unwrap();
    assert!(r.changed_files.is_empty());
    assert!(r.message.contains("already connected"));
    assert_eq!(fs::read_to_string(&f).unwrap(), first);
    assert_eq!(fs::read_to_string(fsutil::state_path(&f)).unwrap(), state1);
    // previous value survives a second connect and is restored
    disconnect(&env, "claude-code").unwrap();
    assert_eq!(
        read_json(&f),
        serde_json::json!({"env": {"ANTHROPIC_BASE_URL": "https://old.example"}})
    );
}

#[test]
fn claude_restores_overwritten_values_and_keeps_pristine_backup() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    let original = "{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"old-token\",\"X\":\"1\"}}";
    write(&f, original);
    connect(&env, "claude-code", &hub()).unwrap();
    // new hub key: connect again overwrites, but the recorded previous stays "old-token"
    let mut h2 = hub();
    h2.api_key = "sk-hub-rotated".into();
    connect(&env, "claude-code", &h2).unwrap();
    assert_eq!(
        read_json(&f)["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-hub-rotated"
    );
    assert_eq!(
        fs::read_to_string(fsutil::backup_path(&f)).unwrap(),
        original
    );
    disconnect(&env, "claude-code").unwrap();
    assert_eq!(
        read_json(&f),
        serde_json::json!({"env": {"ANTHROPIC_AUTH_TOKEN": "old-token", "X": "1"}})
    );
}

#[test]
fn claude_invalid_json_is_never_overwritten() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    write(&f, "{ \"env\": { broken");
    let err = connect(&env, "claude-code", &hub()).unwrap_err();
    assert!(matches!(err, ConnectError::Parse { .. }), "{err:?}");
    assert_eq!(fs::read_to_string(&f).unwrap(), "{ \"env\": { broken");
    assert!(!fsutil::backup_path(&f).exists());
    assert!(!fsutil::state_path(&f).exists());

    // non-object env is also refused untouched
    write(&f, "{\"env\": \"nope\"}");
    assert!(matches!(
        connect(&env, "claude-code", &hub()),
        Err(ConnectError::Parse { .. })
    ));
    assert_eq!(fs::read_to_string(&f).unwrap(), "{\"env\": \"nope\"}");
}

#[test]
fn disconnect_with_invalid_file_leaves_it_alone() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    connect(&env, "claude-code", &hub()).unwrap();
    fs::write(&f, "not json").unwrap();
    assert!(matches!(
        disconnect(&env, "claude-code"),
        Err(ConnectError::Parse { .. })
    ));
    assert_eq!(fs::read_to_string(&f).unwrap(), "not json");
    assert!(fsutil::state_path(&f).exists());
}

#[test]
fn disconnect_when_not_connected_is_noop() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    write(&f, "{\"a\":1}");
    let r = disconnect(&env, "claude-code").unwrap();
    assert!(r.changed_files.is_empty());
    assert!(r.message.contains("not connected"));
    assert_eq!(fs::read_to_string(&f).unwrap(), "{\"a\":1}");
}

// ---------------------------------------------------------- opencode ----

#[test]
fn opencode_roundtrip() {
    let (_d, env) = setup();
    let f = opencode_dir(&env).join("opencode.json");
    let original = r#"{
  "$schema": "https://opencode.ai/config.json",
  "theme": "tokyonight",
  "model": "anthropic/claude-sonnet-4-5",
  "provider": {
    "ollama": {
      "npm": "@ai-sdk/openai-compatible"
    }
  }
}
"#;
    write(&f, original);
    connect(&env, "opencode", &hub()).unwrap();
    let v = read_json(&f);
    let p = &v["provider"]["9aihub"];
    assert_eq!(p["npm"], "@ai-sdk/openai-compatible");
    assert_eq!(p["options"]["baseURL"], "http://127.0.0.1:31391/v1");
    assert_eq!(p["options"]["apiKey"], "sk-hub-test123");
    assert!(p["models"].get("hub/balanced").is_some());
    assert_eq!(v["model"], "9aihub/hub/balanced");
    assert_eq!(v["provider"]["ollama"]["npm"], "@ai-sdk/openai-compatible");
    assert_eq!(v["theme"], "tokyonight");
    assert!(info_for(&env, "opencode").connected);

    let r2 = connect(&env, "opencode", &hub()).unwrap();
    assert!(r2.changed_files.is_empty());

    disconnect(&env, "opencode").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), original);
    assert!(!info_for(&env, "opencode").connected);
}

#[test]
fn opencode_new_file_and_created_provider_removed() {
    let (_d, env) = setup();
    let f = opencode_dir(&env).join("opencode.json");
    connect(&env, "opencode", &hub()).unwrap();
    assert!(f.exists());
    disconnect(&env, "opencode").unwrap();
    assert_eq!(read_json(&f), serde_json::json!({}));
}

#[test]
fn opencode_jsonc_with_comments_is_refused_untouched() {
    let (_d, env) = setup();
    let f = opencode_dir(&env).join("opencode.jsonc");
    let text = "{\n  // my comment\n  \"theme\": \"x\"\n}\n";
    write(&f, text);
    assert!(matches!(
        connect(&env, "opencode", &hub()),
        Err(ConnectError::Parse { .. })
    ));
    assert_eq!(fs::read_to_string(&f).unwrap(), text);
    assert!(!opencode_dir(&env).join("opencode.json").exists());
}

// ------------------------------------------------------------- codex ----

const CODEX_ORIGINAL: &str = r#"# My Codex config
model = "gpt-5-codex" # favourite
approval_policy = "on-request"

[model_providers.ollama]
name = "Ollama"
base_url = "http://localhost:11434/v1"

# profiles below
[profiles.fast]
model = "gpt-5-mini"
"#;

#[test]
fn codex_is_auto_with_model_mapping() {
    let (_d, env) = setup();
    let i = info_for(&env, "codex");
    assert_eq!(i.mode, "auto");
    assert!(i.mappable);
    assert!(i.config_path.unwrap().ends_with("config.toml"));
    assert!(i.instructions.contains("wire_api = \"responses\""));
    assert!(i.instructions.contains("http://127.0.0.1:31391/v1"));

    let f = codex_config(&env);
    write(&f, CODEX_ORIGINAL);
    let opts = ConnectOptions {
        model_overrides: [(
            "model".to_string(),
            "anthropic/claude-sonnet-4-5".to_string(),
        )]
        .into_iter()
        .collect(),
    };
    let r = crate::connect_with(&env, "codex", &hub(), &opts).unwrap();
    assert!(
        r.message.contains("anthropic/claude-sonnet-4-5"),
        "{}",
        r.message
    );
    let parsed: toml::Value = toml::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(
        parsed["model"].as_str(),
        Some("anthropic/claude-sonnet-4-5")
    );
    assert_eq!(parsed["model_provider"].as_str(), Some("9aihub"));
    let p = &parsed["model_providers"]["9aihub"];
    assert_eq!(p["wire_api"].as_str(), Some("responses"));
    assert_eq!(p["base_url"].as_str(), Some("http://127.0.0.1:31391/v1"));
    assert_eq!(
        p["experimental_bearer_token"].as_str(),
        Some("sk-hub-test123")
    );
    assert_eq!(p["name"].as_str(), Some("9AIHub"));

    let d = crate::client_details(&env, "codex", &hub()).unwrap();
    assert_eq!(d.protocol, "openai");
    assert_eq!(d.endpoint, "http://127.0.0.1:31391/v1");
    assert_eq!(
        d.model_overrides.get("model").map(String::as_str),
        Some("anthropic/claude-sonnet-4-5")
    );
    assert!(d.slots[0].managed);

    // Re-connect without the override falls back to the hub default.
    connect(&env, "codex", &hub()).unwrap();
    let parsed: toml::Value = toml::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(parsed["model"].as_str(), Some("hub/balanced"));

    // Unknown slot is rejected.
    let bad = ConnectOptions {
        model_overrides: [("small_model".to_string(), "x".to_string())]
            .into_iter()
            .collect(),
    };
    assert!(matches!(
        crate::connect_with(&env, "codex", &hub(), &bad),
        Err(ConnectError::Invalid(_))
    ));

    let r = disconnect(&env, "codex").unwrap();
    assert!(r.message.contains("no longer uses 9AIHub"), "{}", r.message);
    assert_eq!(fs::read_to_string(&f).unwrap(), CODEX_ORIGINAL);
    assert!(!fsutil::state_path(&f).exists());
    assert!(!info_for(&env, "codex").connected);
    // Nothing to do the second time.
    let r = disconnect(&env, "codex").unwrap();
    assert!(r.changed_files.is_empty());
}

#[test]
fn codex_preview_applies_mapping() {
    let opts = ConnectOptions {
        model_overrides: [("model".to_string(), "hub/best".to_string())]
            .into_iter()
            .collect(),
    };
    let text = crate::preview_instructions("codex", &hub(), &opts).unwrap();
    assert!(text.contains("model = \"hub/best\""), "{text}");
    assert!(text.contains("experimental_bearer_token = \"sk-hub-test123\""));
}

#[test]
fn codex_writer_roundtrip_preserves_comments() {
    let (_d, env) = setup();
    let f = codex_config(&env);
    write(&f, CODEX_ORIGINAL);
    let r = connect(&env, "codex", &hub()).unwrap();
    assert_eq!(r.changed_files.len(), 1);
    let text = fs::read_to_string(&f).unwrap();
    assert!(text.contains("# My Codex config"));
    assert!(text.contains("# profiles below"));
    assert!(
        text.contains("model = \"hub/balanced\" # favourite"),
        "{text}"
    );
    assert!(text.contains("[model_providers.9aihub]"));
    assert!(text.contains("wire_api = \"responses\""));
    assert!(text.contains("base_url = \"http://127.0.0.1:31391/v1\""));
    // top-level keys stay above the first table
    let first_table = text.find('[').unwrap();
    assert!(
        text.find("model_provider = \"9aihub\"").unwrap() < first_table,
        "{text}"
    );
    let parsed: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        parsed["model_providers"]["ollama"]["name"].as_str(),
        Some("Ollama")
    );
    assert_eq!(
        parsed["profiles"]["fast"]["model"].as_str(),
        Some("gpt-5-mini")
    );
    assert!(info_for(&env, "codex").connected);

    // idempotent
    let r2 = connect(&env, "codex", &hub()).unwrap();
    assert!(r2.changed_files.is_empty());
    assert_eq!(fs::read_to_string(&f).unwrap(), text);

    disconnect(&env, "codex").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), CODEX_ORIGINAL);
    assert!(!info_for(&env, "codex").connected);
}

#[test]
fn codex_writer_new_file_and_existing_table_restore() {
    let (_d, env) = setup();
    let f = codex_config(&env);
    connect(&env, "codex", &hub()).unwrap();
    let text = fs::read_to_string(&f).unwrap();
    assert!(
        !text.contains("[model_providers]\n"),
        "implicit parent table: {text}"
    );
    disconnect(&env, "codex").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap().trim(), "");

    // a pre-existing [model_providers.9aihub] table is restored as a table
    let orig = "[model_providers.9aihub]\nname = \"mine\"\nbase_url = \"http://x/v1\"\n";
    write(&f, orig);
    connect(&env, "codex", &hub()).unwrap();
    disconnect(&env, "codex").unwrap();
    let parsed: toml::Value = toml::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(
        parsed["model_providers"]["9aihub"]["name"].as_str(),
        Some("mine")
    );
    assert!(fs::read_to_string(&f)
        .unwrap()
        .contains("[model_providers.9aihub]"));
}

#[test]
fn codex_invalid_toml_untouched() {
    let (_d, env) = setup();
    let f = codex_config(&env);
    write(&f, "model = [unclosed\n");
    assert!(matches!(
        connect(&env, "codex", &hub()),
        Err(ConnectError::Parse { .. })
    ));
    assert_eq!(fs::read_to_string(&f).unwrap(), "model = [unclosed\n");
    assert!(!fsutil::backup_path(&f).exists());
}

// ----------------------------------------------- detection & manual ----

#[test]
fn detection_by_dirs_and_path() {
    let (d, env) = setup();
    let all = clients(&env, &hub());
    assert_eq!(
        all.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        crate::SUPPORTED.to_vec()
    );
    assert!(all.iter().all(|c| !c.detected && !c.connected));

    fs::create_dir_all(d.path().join(".claude")).unwrap();
    fs::create_dir_all(d.path().join(".cursor")).unwrap();
    fs::create_dir_all(
        d.path()
            .join(".vscode/extensions/saoudrizwan.claude-dev-3.40.0"),
    )
    .unwrap();
    let bin = d.path().join("bin");
    for b in [
        "codex", "opencode", "qwen", "droid", "dsh", "kilo", "zed", "crush", "goose", "aider",
    ] {
        write(&bin.join(b), "#!/bin/sh\n");
    }
    fs::create_dir_all(
        d.path()
            .join(".vscode/extensions/rooveterinaryinc.roo-cline-3.30.0"),
    )
    .unwrap();
    fs::create_dir_all(d.path().join(".continue")).unwrap();
    let env = env.with_path_dirs(vec![bin]);
    for c in clients(&env, &hub()) {
        assert!(c.detected, "{} not detected", c.id);
        assert!(!c.connected);
        assert!(!c.description.is_empty(), "{}", c.id);
        assert!(c.docs_url.starts_with("https://"), "{}", c.id);
    }
    let modes: Vec<_> = clients(&env, &hub())
        .into_iter()
        .map(|c| (c.id, c.mode, c.mappable))
        .collect();
    let s = |id: &str, m: &str, map: bool| (id.to_string(), m.to_string(), map);
    assert_eq!(
        modes,
        vec![
            s("claude-code", "auto", true),
            s("codex", "auto", true),
            s("opencode", "auto", true),
            s("qwen-code", "auto", true),
            s("droid", "auto", true),
            s("deepseek-harness", "auto", false),
            s("cline", "manual", false),
            s("kilo-code", "manual", false),
            s("roo-code", "manual", false),
            s("continue", "manual", false),
            s("zed", "manual", false),
            s("crush", "manual", false),
            s("goose", "manual", false),
            s("aider", "manual", false),
            s("cursor", "manual", false),
        ]
    );
}

#[test]
fn connected_requires_hub_url() {
    let (_d, env) = setup();
    write(
        &claude_settings(&env),
        "{\"env\":{\"ANTHROPIC_BASE_URL\":\"https://api.example.com\"}}",
    );
    assert!(!info_for(&env, "claude-code").connected);
    write(
        &claude_settings(&env),
        "{\"env\":{\"ANTHROPIC_BASE_URL\":\"http://127.0.0.1:31391/\"}}",
    );
    assert!(info_for(&env, "claude-code").connected);
}

#[test]
fn manual_clients_return_instructions() {
    let (_d, env) = setup();
    for id in [
        "cline",
        "cursor",
        "kilo-code",
        "roo-code",
        "continue",
        "zed",
        "crush",
        "goose",
        "aider",
    ] {
        match connect(&env, id, &hub()) {
            Err(ConnectError::Manual(_, instr)) => {
                let url = if id == "goose" {
                    "OPENAI_HOST: http://127.0.0.1:31391"
                } else {
                    "http://127.0.0.1:31391/v1"
                };
                assert!(instr.contains(url), "{id}: {instr}");
                if id != "cursor" {
                    assert!(instr.contains("sk-hub-test123"), "{id}: {instr}");
                    assert!(instr.contains("hub/balanced"), "{id}: {instr}");
                }
            }
            other => panic!("{id}: {other:?}"),
        }
        assert!(matches!(
            disconnect(&env, id),
            Err(ConnectError::Manual(..))
        ));
        let i = info_for(&env, id);
        assert_eq!(i.instructions.contains("sk-hub-test123"), id != "cursor");
        assert!(
            i.instructions.contains("(Docs: https://") || id == "cursor",
            "{id}"
        );
    }
    assert!(info_for(&env, "cline")
        .instructions
        .contains("OpenAI Compatible"));
    // Cursor: no tunnel advice, no key; point users at tools that can reach the hub.
    let cursor = info_for(&env, "cursor").instructions;
    assert!(cursor.contains("not reachable from Cursor"), "{cursor}");
    assert!(cursor.contains("not supported and not"), "{cursor}");
    assert!(
        cursor.contains("Cline, OpenCode or Claude Code"),
        "{cursor}"
    );
    for banned in ["ngrok", "cloudflared", "sk-hub-test123"] {
        assert!(!cursor.contains(banned), "{banned}: {cursor}");
    }
    for c in clients(&env, &hub()) {
        assert!(c.instructions.contains("31391"), "{}", c.id);
    }
}

#[test]
fn unknown_client() {
    let (_d, env) = setup();
    assert!(matches!(
        connect(&env, "vim", &hub()),
        Err(ConnectError::UnknownClient(_))
    ));
    assert!(matches!(
        disconnect(&env, "vim"),
        Err(ConnectError::UnknownClient(_))
    ));
}

#[test]
fn hub_root_normalization() {
    assert_eq!(
        hub_root("http://127.0.0.1:31391/"),
        "http://127.0.0.1:31391"
    );
    assert_eq!(
        hub_root("http://127.0.0.1:31391/v1/"),
        "http://127.0.0.1:31391"
    );
}

// ------------------------------------------------------ model mapping ----

fn opts(pairs: &[(&str, &str)]) -> ConnectOptions {
    ConnectOptions {
        model_overrides: pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[test]
fn claude_model_mapping_roundtrip_and_partial_reconnect() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    let original = r#"{
  "env": {
    "ANTHROPIC_DEFAULT_OPUS_MODEL": "claude-opus-4-6",
    "KEEP": "1"
  }
}
"#;
    write(&f, original);
    let o = opts(&[
        ("opus", "hub/best"),
        ("haiku", "zai/glm-5.4"),
        ("sonnet", " "),
    ]);
    let r = crate::connect_with(&env, "claude-code", &hub(), &o).unwrap();
    assert!(r.message.contains("opus → hub/best"), "{}", r.message);
    let v = read_json(&f);
    assert_eq!(v["env"]["ANTHROPIC_DEFAULT_OPUS_MODEL"], "hub/best");
    assert_eq!(v["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"], "zai/glm-5.4");
    assert!(v["env"].get("ANTHROPIC_DEFAULT_SONNET_MODEL").is_none());
    assert!(v["env"].get("ANTHROPIC_MODEL").is_none());

    let d = crate::client_details(&env, "claude-code", &hub()).unwrap();
    assert!(d.info.connected && d.info.mappable);
    assert_eq!(d.protocol, "anthropic");
    assert_eq!(d.endpoint, "http://127.0.0.1:31391");
    let keys: Vec<_> = d.slots.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, vec!["opus", "sonnet", "haiku", "subagent", "model"]);
    let opus = &d.slots[0];
    assert_eq!(opus.value.as_deref(), Some("hub/best"));
    assert!(opus.managed);
    assert_eq!(opus.setting, "env.ANTHROPIC_DEFAULT_OPUS_MODEL");
    assert!(!d.slots[1].managed && d.slots[1].value.is_none());
    assert_eq!(
        d.model_overrides,
        [("haiku", "zai/glm-5.4"), ("opus", "hub/best")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    );
    assert!(d
        .info
        .instructions
        .contains("ANTHROPIC_DEFAULT_HAIKU_MODEL"));

    // Re-connect with only opus remapped: haiku is undone, opus's recorded
    // previous value stays the user's original.
    crate::connect_with(&env, "claude-code", &hub(), &opts(&[("opus", "hub/fast")])).unwrap();
    let v = read_json(&f);
    assert_eq!(v["env"]["ANTHROPIC_DEFAULT_OPUS_MODEL"], "hub/fast");
    assert!(v["env"].get("ANTHROPIC_DEFAULT_HAIKU_MODEL").is_none());

    // Plain connect drops every override.
    connect(&env, "claude-code", &hub()).unwrap();
    assert_eq!(
        read_json(&f)["env"]["ANTHROPIC_DEFAULT_OPUS_MODEL"],
        "claude-opus-4-6"
    );
    crate::connect_with(
        &env,
        "claude-code",
        &hub(),
        &opts(&[("opus", "hub/best"), ("subagent", "hub/fast")]),
    )
    .unwrap();
    disconnect(&env, "claude-code").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), original);
    assert!(!fsutil::state_path(&f).exists());
}

#[test]
fn invalid_overrides_are_rejected_untouched() {
    let (_d, env) = setup();
    let f = claude_settings(&env);
    write(&f, "{}");
    for o in [
        opts(&[("gpt", "hub/best")]),
        opts(&[("opus", "hub best")]),
        opts(&[("opus", "a\"b")]),
    ] {
        assert!(matches!(
            crate::connect_with(&env, "claude-code", &hub(), &o),
            Err(ConnectError::Invalid(_))
        ));
    }
    assert_eq!(fs::read_to_string(&f).unwrap(), "{}");
    assert!(!fsutil::state_path(&f).exists());
    assert!(matches!(
        crate::connect_with(&env, "cline", &hub(), &opts(&[("model", "hub/best")])),
        Err(ConnectError::Invalid(_))
    ));
    assert!(matches!(
        crate::client_details(&env, "vim", &hub()),
        Err(ConnectError::UnknownClient(_))
    ));
}

#[test]
fn opencode_main_and_small_model() {
    let (_d, env) = setup();
    let f = opencode_dir(&env).join("opencode.json");
    let o = opts(&[("model", "hub/best"), ("small_model", "hub/fast")]);
    crate::connect_with(&env, "opencode", &hub(), &o).unwrap();
    let v = read_json(&f);
    assert_eq!(v["model"], "9aihub/hub/best");
    assert_eq!(v["small_model"], "9aihub/hub/fast");
    let models = &v["provider"]["9aihub"]["models"];
    assert!(models.get("hub/best").is_some() && models.get("hub/fast").is_some());
    let d = crate::client_details(&env, "opencode", &hub()).unwrap();
    assert_eq!(d.slots[0].value.as_deref(), Some("hub/best"));
    assert_eq!(d.slots[0].default.as_deref(), Some("hub/balanced"));
    assert_eq!(d.slots[1].value.as_deref(), Some("hub/fast"));
    // dropping small_model removes it
    crate::connect_with(&env, "opencode", &hub(), &opts(&[("model", "hub/best")])).unwrap();
    assert!(read_json(&f).get("small_model").is_none());
    disconnect(&env, "opencode").unwrap();
    assert_eq!(read_json(&f), serde_json::json!({}));
}

#[test]
fn qwen_roundtrip_keeps_user_providers() {
    let (_d, env) = setup();
    let f = env.home.join(".qwen/settings.json");
    let original = r#"{
  "security": {
    "auth": {
      "selectedType": "qwen-oauth"
    }
  },
  "modelProviders": {
    "openai": [
      {
        "id": "gpt-4o",
        "envKey": "OPENAI_API_KEY",
        "baseUrl": "https://api.openai.com/v1"
      }
    ]
  },
  "model": {
    "name": "qwen3-coder-plus"
  }
}
"#;
    write(&f, original);
    assert!(!info_for(&env, "qwen-code").connected);
    crate::connect_with(&env, "qwen-code", &hub(), &opts(&[("model", "hub/best")])).unwrap();
    let v = read_json(&f);
    assert_eq!(v["security"]["auth"]["selectedType"], "openai");
    assert_eq!(v["model"]["name"], "hub/best");
    assert_eq!(v["env"][QWEN_KEY_VAR], "sk-hub-test123");
    let arr = v["modelProviders"]["openai"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["id"], "gpt-4o");
    assert_eq!(arr[1]["id"], "hub/best");
    assert_eq!(arr[1]["baseUrl"], "http://127.0.0.1:31391/v1");
    assert_eq!(arr[1]["envKey"], QWEN_KEY_VAR);
    assert!(info_for(&env, "qwen-code").connected);

    // switching model replaces our entry instead of piling up entries
    crate::connect_with(&env, "qwen-code", &hub(), &opts(&[("model", "hub/fast")])).unwrap();
    let v = read_json(&f);
    let ids: Vec<_> = v["modelProviders"]["openai"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, vec!["gpt-4o", "hub/fast"]);

    disconnect(&env, "qwen-code").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), original);
}

#[test]
fn qwen_new_file_creates_array() {
    let (_d, env) = setup();
    let f = env.home.join(".qwen/settings.json");
    connect(&env, "qwen-code", &hub()).unwrap();
    let v = read_json(&f);
    assert_eq!(v["modelProviders"]["openai"][0]["id"], "hub/balanced");
    assert!(info_for(&env, "qwen-code").connected);
    disconnect(&env, "qwen-code").unwrap();
    assert_eq!(read_json(&f), serde_json::json!({}));
}

#[test]
fn droid_custom_models_roundtrip() {
    let (_d, env) = setup();
    let f = env.home.join(".factory/settings.json");
    let original = r#"{
  "customModels": [
    {
      "model": "llama3",
      "displayName": "Local",
      "baseUrl": "http://localhost:11434/v1",
      "provider": "generic-chat-completion-api"
    }
  ],
  "autonomyLevel": "medium"
}
"#;
    write(&f, original);
    crate::connect_with(&env, "droid", &hub(), &opts(&[("fast", "hub/fast")])).unwrap();
    let v = read_json(&f);
    let arr = v["customModels"].as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert_eq!(arr[0]["displayName"], "Local");
    assert_eq!(arr[1]["id"], "9aihub-primary");
    assert_eq!(arr[1]["model"], "hub/balanced");
    assert_eq!(arr[1]["provider"], "anthropic");
    assert_eq!(arr[1]["baseUrl"], "http://127.0.0.1:31391");
    assert_eq!(arr[1]["apiKey"], "sk-hub-test123");
    assert_eq!(arr[2]["model"], "hub/fast");
    assert!(info_for(&env, "droid").connected);
    let d = crate::client_details(&env, "droid", &hub()).unwrap();
    assert_eq!(d.slots[1].value.as_deref(), Some("hub/fast"));
    assert!(d.slots[1].managed);
    assert!(d.slots[2].value.is_none() && !d.slots[2].managed);

    connect(&env, "droid", &hub()).unwrap();
    assert_eq!(read_json(&f)["customModels"].as_array().unwrap().len(), 2);
    disconnect(&env, "droid").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), original);
    assert!(!info_for(&env, "droid").connected);
}

#[test]
fn droid_rejects_non_array_custom_models_untouched() {
    let (_d, env) = setup();
    let f = env.home.join(".factory/settings.json");
    write(&f, "{\"customModels\": {}}");
    assert!(matches!(
        connect(&env, "droid", &hub()),
        Err(ConnectError::Parse { .. })
    ));
    assert_eq!(fs::read_to_string(&f).unwrap(), "{\"customModels\": {}}");
}

#[test]
fn manual_clients_report_connected_from_their_config() {
    let (_d, env) = setup();
    assert!(!info_for(&env, "continue").connected);
    write(
        &env.home.join(".continue/config.yaml"),
        "models:\n  - apiBase: http://localhost:31391/v1\n",
    );
    let i = info_for(&env, "continue");
    assert!(i.connected && i.detected);
    assert!(i.config_path.unwrap().ends_with("config.yaml"));
    write(
        &env.home.join(".aider.conf.yml"),
        "openai-api-base: https://other:31391/v1\n",
    );
    assert!(!info_for(&env, "aider").connected);
    write(
        &env.home.join(".config/zed/settings.json"),
        "{ // zed allows comments\n \"api_url\": \"http://127.0.0.1:31391/v1\" }",
    );
    assert!(info_for(&env, "zed").connected);
}

#[test]
fn preview_reflects_overrides() {
    let i = crate::preview_instructions(
        "claude-code",
        &hub(),
        &opts(&[("sonnet", "hub/balanced"), ("haiku", "hub/fast")]),
    )
    .unwrap();
    assert!(
        i.contains("\"ANTHROPIC_DEFAULT_HAIKU_MODEL\": \"hub/fast\""),
        "{i}"
    );
    assert!(
        i.contains("\"ANTHROPIC_AUTH_TOKEN\": \"sk-hub-test123\""),
        "{i}"
    );
    let q = crate::preview_instructions("qwen-code", &hub(), &ConnectOptions::default()).unwrap();
    assert!(q.contains("\"modelProviders\""), "{q}");
    assert!(q.contains("\"id\": \"hub/balanced\""), "{q}");
    assert!(matches!(
        crate::preview_instructions("claude-code", &hub(), &opts(&[("x", "y")])),
        Err(ConnectError::Invalid(_))
    ));
}

// ----------------------------------------------------- deepseek harness ----

#[test]
fn dsh_dotenv_roundtrip_keeps_other_lines_and_restores_values() {
    let (_d, env) = setup();
    let f = dsh_env_file(&env);
    let original = "# my dsh env\nHTTPS_PROXY=http://proxy:8080\n\nexport DEEPSEEK_API_KEY=sk-real-1\nFOO=\"a b\"\n";
    write(&f, original);
    assert!(info_for(&env, "deepseek-harness").detected);
    assert!(!info_for(&env, "deepseek-harness").connected);

    // The `dsh` alias resolves to the canonical id.
    let r = connect(&env, "dsh", &hub()).unwrap();
    assert_eq!(r.client, "deepseek-harness");
    assert_eq!(r.changed_files, vec![f.display().to_string()]);
    assert_eq!(
        fs::read_to_string(fsutil::backup_path(&f)).unwrap(),
        original
    );
    assert!(!r.message.contains("credentials.yaml"), "{}", r.message);
    assert_eq!(
        fs::read_to_string(&f).unwrap(),
        "# my dsh env\nHTTPS_PROXY=http://proxy:8080\n\nDEEPSEEK_API_KEY=sk-hub-test123\nFOO=\"a b\"\n\
         DEEPSEEK_BASE_URL=http://127.0.0.1:31391\n"
    );
    let i = info_for(&env, "deepseek-harness");
    assert!(i.connected);
    assert_eq!(i.mode, "auto");
    assert!(!i.mappable);
    let d = crate::client_details(&env, "dsh", &hub()).unwrap();
    assert_eq!(d.protocol, "anthropic");
    assert_eq!(d.endpoint, "http://127.0.0.1:31391");

    // Idempotent.
    let again = connect(&env, "deepseek-harness", &hub()).unwrap();
    assert!(again.changed_files.is_empty(), "{again:?}");

    // The user adds a line while connected; disconnect keeps it.
    let mut text = fs::read_to_string(&f).unwrap();
    text.push_str("BAR=1\n");
    write(&f, &text);
    let r = disconnect(&env, "dsh").unwrap();
    assert_eq!(r.changed_files, vec![f.display().to_string()]);
    assert_eq!(
        fs::read_to_string(&f).unwrap(),
        "# my dsh env\nHTTPS_PROXY=http://proxy:8080\n\nexport DEEPSEEK_API_KEY=sk-real-1\nFOO=\"a b\"\nBAR=1\n"
    );
    assert!(!fsutil::state_path(&f).exists());
    assert!(!info_for(&env, "deepseek-harness").connected);
}

#[test]
fn dsh_new_file_and_saved_key_warning() {
    let (d, env) = setup();
    write(
        &d.path().join(".dsh/.credentials.yaml"),
        "refs:\n  DEEPSEEK_API_KEY: sk-real\n",
    );
    let r = connect(&env, "deepseek-harness", &hub()).unwrap();
    let f = dsh_env_file(&env);
    assert!(r.backups.is_empty(), "no backup for a file we created");
    assert_eq!(
        fs::read_to_string(&f).unwrap(),
        "DEEPSEEK_BASE_URL=http://127.0.0.1:31391\nDEEPSEEK_API_KEY=sk-hub-test123\n"
    );
    assert!(r.message.contains("Clear API key"), "{}", r.message);
    disconnect(&env, "deepseek-harness").unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), "");
    // Never wrote the credentials file.
    assert_eq!(
        fs::read_to_string(d.path().join(".dsh/.credentials.yaml")).unwrap(),
        "refs:\n  DEEPSEEK_API_KEY: sk-real\n"
    );
}

#[test]
fn dsh_instructions_and_connected_detection() {
    let (_d, env) = setup();
    let i = info_for(&env, "deepseek-harness");
    assert!(!i.detected);
    for want in [
        "DEEPSEEK_BASE_URL=http://127.0.0.1:31391",
        "DEEPSEEK_API_KEY=sk-hub-test123",
        "~/.dsh/.env",
        "9aihub connect dsh",
    ] {
        assert!(i.instructions.contains(want), "{want}: {}", i.instructions);
    }
    write(
        &dsh_env_file(&env),
        "DEEPSEEK_BASE_URL=\"http://localhost:9/v1\"\n",
    );
    assert!(!info_for(&env, "deepseek-harness").connected);
    write(
        &dsh_env_file(&env),
        "DEEPSEEK_BASE_URL='http://127.0.0.1:31391/v1' # hub\n",
    );
    assert!(info_for(&env, "deepseek-harness").connected);
    assert!(matches!(
        crate::connect_with(&env, "dsh", &hub(), &opts(&[("model", "hub/best")])),
        Err(ConnectError::Invalid(_))
    ));
}
