//! hub-connect file safety end to end: symlinked configs, permissions, temp
//! files and concurrent connects (QA Q9 / security S4).

use std::fs;
use std::path::Path;

#[cfg(unix)]
use hub_connect::disconnect;
use hub_connect::{connect, Env, HubEndpoint};

fn hub() -> HubEndpoint {
    HubEndpoint {
        base_url: "http://127.0.0.1:31391".into(),
        api_key: "sk-hub-test123".into(),
        default_model: "hub/balanced".into(),
    }
}

fn temp_files(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp"))
        .collect()
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[cfg(unix)]
#[test]
fn symlinked_claude_settings_stay_a_symlink() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let env = Env::with_home(d.path());
    let dotfiles = d.path().join("dotfiles");
    let claude = d.path().join(".claude");
    fs::create_dir_all(&dotfiles).unwrap();
    fs::create_dir_all(&claude).unwrap();
    let real = dotfiles.join("settings.json");
    fs::write(&real, "{\n  \"model\": \"opus\"\n}\n").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
    let link = claude.join("settings.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    connect(&env, "claude-code", &hub()).unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    let text = fs::read_to_string(&real).unwrap();
    assert!(text.contains("sk-hub-test123"), "{text}");
    assert_eq!(mode(&real), 0o600, "file holding the hub key must be 0600");
    let bak = claude.join("settings.json.9aihub.bak");
    assert_eq!(mode(&bak), 0o600);
    assert_eq!(
        fs::read_to_string(&bak).unwrap(),
        "{\n  \"model\": \"opus\"\n}\n"
    );
    assert_eq!(mode(&claude.join("settings.json.9aihub.json")), 0o600);
    assert!(temp_files(&claude).is_empty() && temp_files(&dotfiles).is_empty());

    disconnect(&env, "claude-code").unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&real).unwrap()).unwrap();
    assert_eq!(v, serde_json::json!({"model": "opus"}));
    assert!(temp_files(&claude).is_empty() && temp_files(&dotfiles).is_empty());
}

#[test]
fn concurrent_connects_leave_valid_json() {
    let d = tempfile::tempdir().unwrap();
    let env = Env::with_home(d.path());
    let file = d.path().join(".claude/settings.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{\"model\": \"opus\"}").unwrap();
    let threads: Vec<_> = (0..2)
        .map(|t| {
            let env = env.clone();
            std::thread::spawn(move || {
                for i in 0..25 {
                    let mut h = hub();
                    h.api_key = format!("sk-hub-t{t}-{i}");
                    connect(&env, "claude-code", &h).unwrap();
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(v["model"], "opus");
    let key = v["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .unwrap_or_default();
    assert!(key == "sk-hub-t0-24" || key == "sk-hub-t1-24", "{v}");
    assert!(temp_files(file.parent().unwrap()).is_empty());
    #[cfg(unix)]
    assert_eq!(mode(&file), 0o600);
}
