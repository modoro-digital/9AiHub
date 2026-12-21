use super::*;
use hub_router::RouterConfig;
use pretty_assertions::assert_eq;

fn router() -> RouterConfig {
    RouterConfig {
        profiles: vec![],
        default_profile: "balanced".into(),
        model_map: Default::default(),
    }
}

fn config() -> Config {
    Config {
        host: "127.0.0.1".into(),
        port: DEFAULT_PORT,
        api_key: String::new(),
        admin_token: String::new(),
        router: router(),
        squeeze: SqueezeConfig::default(),
        retention_days: 30,
    }
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn log(id: &str, ts_ms: i64, provider: &str, status: u16, cost: f64) -> RequestLog {
    RequestLog {
        id: id.into(),
        ts_ms,
        client_format: "anthropic-messages".into(),
        client: Some("claude-code".into()),
        requested_model: "claude-sonnet".into(),
        provider: Some(provider.into()),
        model: Some("m".into()),
        account_id: Some("acc1".into()),
        profile: Some("balanced".into()),
        tier: Some("t1".into()),
        status,
        stream: true,
        latency_ms: 100,
        ttft_ms: Some(20),
        input_tokens: 1000,
        output_tokens: 50,
        cache_read_tokens: 3,
        cache_write_tokens: 4,
        cost_usd: cost,
        squeeze_saved_tokens: 10,
        saved_usd: 0.01,
        attempts: 1,
        route_reason: "profile balanced tier 1".into(),
        error: None,
    }
}

#[test]
fn api_key_format() {
    let k = Config::generate_api_key();
    assert!(k.starts_with("sk-hub-"));
    let suffix = &k["sk-hub-".len()..];
    assert_eq!(suffix.len(), 32);
    assert!(suffix.chars().all(|c| c.is_ascii_alphanumeric()));
    assert_ne!(k, Config::generate_api_key());
}

#[test]
fn paths_under_and_ensure_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("home");
    let p = Paths::under(&root);
    assert_eq!(p.config_file, root.join("config.toml"));
    assert_eq!(p.db_file, root.join("9aihub.db"));
    assert_eq!(p.secrets_file, root.join("secrets.json"));
    assert_eq!(p.providers_dir, root.join("providers"));
    p.ensure_dirs().unwrap();
    assert!(p.providers_dir.is_dir());
    #[cfg(unix)]
    assert_eq!(mode(&root), 0o700);
}

/// Env-dependent checks live in one test to avoid races between tests.
#[test]
fn env_overrides() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("NINEAIHUB_HOME", dir.path());
    let p = Paths::resolve();
    std::env::remove_var("NINEAIHUB_HOME");
    assert_eq!(p, Paths::under(dir.path()));

    std::env::set_var("NINEAIHUB_SECRETS", "file");
    let s = SecretStore::new(&p);
    std::env::remove_var("NINEAIHUB_SECRETS");
    assert_eq!(s.backend(), "file");

    let def = Paths::resolve();
    assert!(
        def.config_file.ends_with("9aihub/config.toml")
            || def.config_file.ends_with(".9aihub/config.toml")
    );
}

#[test]
fn config_roundtrip_and_perms() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub").join("config.toml");
    let mut cfg = config();
    cfg.api_key = Config::generate_api_key();
    cfg.admin_token = Config::generate_admin_token();
    cfg.port = 40000;
    cfg.retention_days = 7;
    cfg.router
        .model_map
        .insert("claude-*".into(), "hub/balanced".into());
    cfg.squeeze.exempt_tools = vec!["Foo".into()];
    cfg.save(&path).unwrap();
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    let loaded = Config::load_or_create(&path).unwrap();
    assert_eq!(loaded, cfg);
    // No temp files left behind.
    let entries: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
    assert_eq!(entries.len(), 1);
}

#[test]
fn load_generates_missing_api_key_and_fills_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "port = 1234\n[router]\nprofiles = []\ndefault_profile = \"cheap\"\n",
    )
    .unwrap();
    let cfg = Config::load_or_create(&path).unwrap();
    assert_eq!(cfg.port, 1234);
    assert_eq!(cfg.host, "127.0.0.1");
    assert_eq!(cfg.retention_days, 30);
    assert_eq!(cfg.router.default_profile, "cheap");
    assert_eq!(cfg.squeeze, SqueezeConfig::default());
    assert!(cfg.api_key.starts_with("sk-hub-"));
    // Persisted: reloading yields the same key.
    let again = Config::load_or_create(&path).unwrap();
    assert_eq!(again.api_key, cfg.api_key);
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
}

#[test]
fn hand_written_router_table_may_omit_keys() {
    let cfg = Config::parse("[router.model_map]\n\"claude-*\" = \"hub/cheap\"\n").unwrap();
    assert_eq!(cfg.router.profiles, hub_router::default_profiles());
    assert_eq!(cfg.router.default_profile, "balanced");
    assert_eq!(cfg.router.model_map["claude-*"], "hub/cheap");
    let cfg = Config::parse("[router]\ndefault_profile = \"best\"\n").unwrap();
    assert_eq!(cfg.router.profiles, hub_router::default_profiles());
    assert_eq!(cfg.router.default_profile, "best");
    let cfg = Config::parse("[router]\n").unwrap();
    assert_eq!(cfg.router, RouterConfig::default());
}

#[test]
fn invalid_config_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "port = \"nope\"").unwrap();
    assert!(matches!(
        Config::load_or_create(&path),
        Err(StoreError::Config(_))
    ));
}

#[test]
fn store_insert_and_recent() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    let mut a = log("a", t - 1000, "anthropic", 200, 0.5);
    a.client = None;
    a.ttft_ms = None;
    a.error = Some("boom".into());
    a.stream = false;
    s.insert_request(&a).unwrap();
    s.insert_request(&log("b", t, "openai", 200, 0.25)).unwrap();
    let r = s.recent_requests(10).unwrap();
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].id, "b");
    assert_eq!(r[1], a);
    assert_eq!(s.recent_requests(1).unwrap().len(), 1);
}

#[test]
fn store_stats() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    s.insert_request(&log("old", t - 10_000_000, "openai", 200, 9.0))
        .unwrap();
    s.insert_request(&log("1", t, "openai", 200, 1.0)).unwrap();
    s.insert_request(&log("2", t, "anthropic", 429, 0.0))
        .unwrap();
    let mut e = log("3", t, "anthropic", 200, 2.0);
    e.error = Some("stream cut".into());
    s.insert_request(&e).unwrap();
    s.insert_request(&log("4", t, "anthropic", 200, 0.5))
        .unwrap();
    let mut unrouted = log("5", t, "x", 400, 0.0);
    unrouted.provider = None;
    s.insert_request(&unrouted).unwrap();

    let st = s.stats_since(t - 1000).unwrap();
    assert_eq!(st.requests, 5);
    assert_eq!(st.errors, 3);
    assert_eq!(st.input_tokens, 5000);
    assert_eq!(st.output_tokens, 250);
    assert!((st.cost_usd - 3.5).abs() < 1e-9);
    assert_eq!(st.saved_tokens, 50);
    assert!((st.avg_latency_ms - 100.0).abs() < 1e-9);
    assert_eq!(st.by_provider.len(), 2);
    assert_eq!(st.by_provider[0].provider, "anthropic");
    assert_eq!(st.by_provider[0].requests, 3);
    assert_eq!(st.by_provider[0].errors, 2);
    assert!((st.by_provider[0].cost_usd - 2.5).abs() < 1e-9);
    assert_eq!(st.by_provider[1].provider, "openai");

    let empty = s.stats_since(t + 1_000_000).unwrap();
    assert_eq!(empty, Stats::default());
}

#[test]
fn store_daily_series_zero_filled() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    let day_ms = 86_400_000;
    s.insert_request(&log("today", t, "openai", 200, 1.0))
        .unwrap();
    s.insert_request(&log("today2", t, "openai", 200, 1.0))
        .unwrap();
    s.insert_request(&log("old", t - 3 * day_ms, "openai", 200, 4.0))
        .unwrap();
    s.insert_request(&log("ancient", t - 30 * day_ms, "openai", 200, 4.0))
        .unwrap();

    assert!(s.daily_series(0).unwrap().is_empty());
    let series = s.daily_series(7).unwrap();
    assert_eq!(series.len(), 7);
    let today = chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();
    let last = series.last().unwrap();
    assert_eq!(last.date, today);
    assert_eq!(last.requests, 2);
    assert!((last.cost_usd - 2.0).abs() < 1e-9);
    assert_eq!(last.saved_tokens, 20);
    let total: u64 = series.iter().map(|p| p.requests).sum();
    assert_eq!(total, 3);
    assert!(series.windows(2).all(|w| w[0].date < w[1].date));
    assert_eq!(series.iter().filter(|p| p.requests == 0).count(), 5);
}

#[test]
fn store_spend_by_tier_and_prune() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    s.insert_request(&log("1", t, "openai", 200, 1.0)).unwrap();
    s.insert_request(&log("2", t, "openai", 200, 0.5)).unwrap();
    let mut other = log("3", t, "openai", 200, 2.0);
    other.tier = Some("t2".into());
    s.insert_request(&other).unwrap();
    let mut no_profile = log("4", t, "openai", 200, 7.0);
    no_profile.profile = None;
    s.insert_request(&no_profile).unwrap();
    s.insert_request(&log("old", t - 5 * 86_400_000, "openai", 200, 9.0))
        .unwrap();

    let day = store::local_day(t);
    let spend = s.spend_by_tier(&day).unwrap();
    assert_eq!(
        spend,
        vec![
            ("balanced".to_string(), "t1".to_string(), 1.5),
            ("balanced".to_string(), "t2".to_string(), 2.0)
        ]
    );
    assert!(s.spend_by_tier("1999-01-01").unwrap().is_empty());

    assert_eq!(s.prune_older_than(t - 86_400_000).unwrap(), 1);
    assert_eq!(s.recent_requests(100).unwrap().len(), 4);
    assert_eq!(s.prune_older_than(t - 86_400_000).unwrap(), 0);
}

#[test]
fn store_migrations_idempotent_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("data").join("9aihub.db");
    {
        let s = Store::open(&db).unwrap();
        s.insert_request(&log("1", now_ms(), "openai", 200, 1.0))
            .unwrap();
    }
    let s = Store::open(&db).unwrap();
    let s2 = Store::open(&db).unwrap();
    assert_eq!(s.recent_requests(10).unwrap().len(), 1);
    assert_eq!(s2.recent_requests(10).unwrap().len(), 1);
    let conn = rusqlite::Connection::open(&db).unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
    let jm: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(jm.to_lowercase(), "wal");
}

#[test]
fn store_is_send_sync_clone_and_shared() {
    fn assert_traits<T: Send + Sync + Clone + 'static>() {}
    assert_traits::<Store>();
    assert_traits::<SecretStore>();
    let s = Store::open_in_memory().unwrap();
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let s = s.clone();
            std::thread::spawn(move || {
                for j in 0..25 {
                    s.insert_request(&log(&format!("{i}-{j}"), now_ms(), "openai", 200, 0.0))
                        .unwrap();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(s.stats_since(0).unwrap().requests, 100);
}

#[test]
fn account_crud() {
    let s = Store::open_in_memory().unwrap();
    let mut a = Account {
        id: "acc-1".into(),
        provider: "openai".into(),
        label: "Work".into(),
        enabled: true,
        base_url: None,
        created_at_ms: 1,
    };
    let b = Account {
        id: "acc-2".into(),
        provider: "anthropic".into(),
        label: "Personal".into(),
        enabled: false,
        base_url: Some("http://localhost:1234".into()),
        created_at_ms: 2,
    };
    s.insert_account(&a).unwrap();
    s.insert_account(&b).unwrap();
    assert!(s.insert_account(&a).is_err());
    assert_eq!(s.get_account("acc-2").unwrap(), b);
    assert_eq!(s.list_accounts().unwrap(), vec![b.clone(), a.clone()]);

    a.label = "Renamed".into();
    a.enabled = false;
    a.base_url = Some("https://x".into());
    s.update_account(&a).unwrap();
    assert_eq!(s.get_account("acc-1").unwrap(), a);

    s.delete_account("acc-1").unwrap();
    assert!(matches!(
        s.get_account("acc-1"),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        s.delete_account("acc-1"),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(s.update_account(&a), Err(StoreError::NotFound(_))));
    assert_eq!(s.list_accounts().unwrap(), vec![b]);
}

#[test]
fn secret_file_backend_roundtrip_and_perms() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cfg").join("secrets.json");
    let s = SecretStore::file_only(&path);
    assert_eq!(s.backend(), "file");
    assert_eq!(s.get("a").unwrap(), None);
    s.delete("a").unwrap();
    s.set("a", "sk-secret-a").unwrap();
    s.set("b", "sk-secret-b").unwrap();
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    assert_eq!(s.get("a").unwrap().as_deref(), Some("sk-secret-a"));
    s.set("a", "sk-new").unwrap();
    // A second handle on the same file sees the data.
    let s2 = SecretStore::file_only(&path);
    assert_eq!(s2.get("a").unwrap().as_deref(), Some("sk-new"));
    s.delete("a").unwrap();
    assert_eq!(s.get("a").unwrap(), None);
    assert_eq!(s.get("b").unwrap().as_deref(), Some("sk-secret-b"));
    let entries: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
    assert_eq!(entries.len(), 1, "no temp files left behind");
}

#[test]
#[ignore = "touches the real OS keychain; run manually"]
fn secret_keychain_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let s = SecretStore::new(&Paths::under(dir.path()));
    assert_eq!(s.backend(), "keychain");
    let id = format!("test-{}", uuid::Uuid::new_v4());
    assert_eq!(s.get(&id).unwrap(), None);
    s.set(&id, "v").unwrap();
    assert_eq!(s.get(&id).unwrap().as_deref(), Some("v"));
    s.delete(&id).unwrap();
    assert_eq!(s.get(&id).unwrap(), None);
}

#[test]
fn admin_token_format_and_generated_on_load() {
    let t = Config::generate_admin_token();
    assert!(t.starts_with(ADMIN_TOKEN_PREFIX));
    assert_eq!(t.len(), ADMIN_TOKEN_PREFIX.len() + 32);
    assert_ne!(t, Config::generate_admin_token());

    // New file: both secrets generated and distinct.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let cfg = Config::load_or_create(&path).unwrap();
    assert!(cfg.admin_token.starts_with(ADMIN_TOKEN_PREFIX));
    assert_ne!(cfg.admin_token, cfg.api_key);

    // Old config without admin_token: generated once, persisted, api_key kept.
    std::fs::write(&path, "api_key = \"sk-hub-old\"\n").unwrap();
    let a = Config::load_or_create(&path).unwrap();
    assert_eq!(a.api_key, "sk-hub-old");
    assert!(a.admin_token.starts_with(ADMIN_TOKEN_PREFIX));
    let b = Config::load_or_create(&path).unwrap();
    assert_eq!(a.admin_token, b.admin_token);

    // An admin token equal to the proxy key is never accepted.
    std::fs::write(
        &path,
        "api_key = \"sk-hub-x\"\nadmin_token = \"sk-hub-x\"\n",
    )
    .unwrap();
    let c = Config::load_or_create(&path).unwrap();
    assert_ne!(c.admin_token, c.api_key);
}

fn mem() -> secrets::Backend {
    secrets::Backend::Memory(parking_lot::Mutex::new(Default::default()))
}

#[test]
fn secret_backend_is_recorded_and_reused() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    assert_eq!(recorded_backend(&paths), None);

    // First run without a keychain: file backend, recorded.
    let s = SecretStore::choose(&paths, || Err("no keychain".into()), mem);
    assert_eq!(s.backend(), "file");
    assert_eq!(s.backend_source(), "probed");
    assert_eq!(recorded_backend(&paths), Some("file"));
    s.set("acc1", "sk-file").unwrap();

    // Next run: the keychain works now, but the recorded file backend is kept.
    let s = SecretStore::choose(&paths, || Ok(()), mem);
    assert_eq!(s.backend(), "file");
    assert_eq!(s.backend_source(), "recorded");
    assert_eq!(s.get("acc1").unwrap().as_deref(), Some("sk-file"));
}

#[test]
fn recorded_keychain_is_reused_and_file_keys_are_migrated() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    std::fs::write(
        paths.secrets_file.with_file_name(BACKEND_MARKER_FILE),
        "keychain\n",
    )
    .unwrap();

    // Keychain unavailable this run: temporary file backend, record unchanged.
    let s = SecretStore::choose(&paths, || Err("locked".into()), mem);
    assert_eq!(s.backend(), "file");
    assert_eq!(s.backend_source(), "temporary");
    s.set("acc1", "sk-saved-while-locked").unwrap();
    assert_eq!(recorded_backend(&paths), Some("keychain"));

    // Keychain back: the key saved to the file is found and migrated.
    let s = SecretStore::choose(&paths, || Ok(()), mem);
    assert_eq!(s.backend(), "keychain");
    assert_eq!(
        s.get("acc1").unwrap().as_deref(),
        Some("sk-saved-while-locked")
    );
    let file = SecretStore::file_only(&paths.secrets_file);
    assert_eq!(file.get("acc1").unwrap(), None, "migrated out of the file");
    assert_eq!(
        s.get("acc1").unwrap().as_deref(),
        Some("sk-saved-while-locked")
    );
}
