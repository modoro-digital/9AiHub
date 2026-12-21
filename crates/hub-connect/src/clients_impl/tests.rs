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
fn codex_is_manual_in_mvp() {
    let (_d, env) = setup();
    let err = connect(&env, "codex", &hub()).unwrap_err();
    match err {
        ConnectError::Manual(name, instr) => {
            assert_eq!(name, "Codex CLI");
            assert!(instr.contains("responses"));
            assert!(instr.contains("http://127.0.0.1:31391/v1"));
            assert!(instr.contains("sk-hub-test123"));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        disconnect(&env, "codex"),
        Err(ConnectError::Manual(..))
    ));
    assert!(!codex_config(&env).exists());
    let i = info_for(&env, "codex");
    assert_eq!(i.mode, "manual");
    assert!(i.config_path.unwrap().ends_with("config.toml"));
}

#[test]
fn codex_writer_roundtrip_preserves_comments() {
    let (_d, env) = setup();
    let f = codex_config(&env);
    write(&f, CODEX_ORIGINAL);
    let r = codex_v02::connect(&env, &hub()).unwrap();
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
    let r2 = codex_v02::connect(&env, &hub()).unwrap();
    assert!(r2.changed_files.is_empty());
    assert_eq!(fs::read_to_string(&f).unwrap(), text);

    codex_v02::disconnect(&env).unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), CODEX_ORIGINAL);
    assert!(!info_for(&env, "codex").connected);
}

#[test]
fn codex_writer_new_file_and_existing_table_restore() {
    let (_d, env) = setup();
    let f = codex_config(&env);
    codex_v02::connect(&env, &hub()).unwrap();
    let text = fs::read_to_string(&f).unwrap();
    assert!(
        !text.contains("[model_providers]\n"),
        "implicit parent table: {text}"
    );
    codex_v02::disconnect(&env).unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap().trim(), "");

    // a pre-existing [model_providers.9aihub] table is restored as a table
    let orig = "[model_providers.9aihub]\nname = \"mine\"\nbase_url = \"http://x/v1\"\n";
    write(&f, orig);
    codex_v02::connect(&env, &hub()).unwrap();
    codex_v02::disconnect(&env).unwrap();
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
        codex_v02::connect(&env, &hub()),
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
    write(&bin.join("codex"), "#!/bin/sh\n");
    write(&bin.join("opencode"), "#!/bin/sh\n");
    let env = env.with_path_dirs(vec![bin]);
    for c in clients(&env, &hub()) {
        assert!(c.detected, "{} not detected", c.id);
        assert!(!c.connected);
    }
    let modes: Vec<_> = clients(&env, &hub())
        .into_iter()
        .map(|c| (c.id, c.mode))
        .collect();
    assert_eq!(
        modes,
        vec![
            ("claude-code".to_string(), "auto".to_string()),
            ("codex".into(), "manual".into()),
            ("opencode".into(), "auto".into()),
            ("cline".into(), "manual".into()),
            ("cursor".into(), "manual".into()),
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
    for id in ["cline", "cursor"] {
        match connect(&env, id, &hub()) {
            Err(ConnectError::Manual(_, instr)) => {
                assert!(instr.contains("http://127.0.0.1:31391/v1"), "{id}: {instr}");
                if id == "cline" {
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
        assert_eq!(i.instructions.contains("sk-hub-test123"), id == "cline");
        assert_eq!(i.config_path, None);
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
