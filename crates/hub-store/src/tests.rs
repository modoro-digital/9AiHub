use super::*;
use hub_router::RouterConfig;
use pretty_assertions::assert_eq;

fn router() -> RouterConfig {
    RouterConfig {
        combos: Vec::new(),
        profiles: vec![],
        default_profile: "balanced".into(),
        model_map: Default::default(),
        ..Default::default()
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
        viewer_token: None,
        view_hosts: Vec::new(),
        bridges: Default::default(),
        public: PublicConfig::default(),
        server: ServerConfig::default(),
        profiles_added: PROFILES_ADDED_LATER.iter().map(|s| s.to_string()).collect(),
        quota: Default::default(),
        catalog: Default::default(),
        guard: Default::default(),
        shield: Default::default(),
        prove: Default::default(),
        decision: Default::default(),
    }
}

#[test]
fn old_configs_get_new_builtin_profiles_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    // A 0.1.0 config: profiles persisted, no `free` or `subscription`.
    let mut old = Config {
        api_key: Config::generate_api_key(),
        admin_token: Config::generate_admin_token(),
        ..Config::default()
    };
    old.router
        .profiles
        .retain(|p| p.id != "free" && p.id != "subscription");
    old.profiles_added.clear();
    old.save(&path).unwrap();
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("profiles_added"));

    let cfg = Config::load_or_create(&path).unwrap();
    let ids: Vec<&str> = cfg.router.profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["best", "balanced", "cheap", "free", "subscription"]
    );
    assert_eq!(cfg.profiles_added, vec!["free", "subscription"]);

    // The user deletes it: it stays deleted.
    let mut cfg = cfg;
    cfg.router.profiles.retain(|p| p.id != "free");
    cfg.save(&path).unwrap();
    let again = Config::load_or_create(&path).unwrap();
    assert!(again.router.profiles.iter().all(|p| p.id != "free"));

    // New configs already have it and are not rewritten for it.
    let fresh = dir.path().join("fresh.toml");
    let cfg = Config::load_or_create(&fresh).unwrap();
    assert!(cfg.router.profiles.iter().any(|p| p.id == "free"));
    let mut c2 = cfg.clone();
    assert!(!c2.add_new_builtin_profiles());
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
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
        billing: None,
        key_id: None,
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
    let today = jiff::Zoned::now().date().to_string();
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
    assert_eq!(v, store::MIGRATIONS.len() as i64);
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

// ------------------------------------------------------------- analytics

fn varied(
    id: &str,
    ts_ms: i64,
    provider: Option<&str>,
    model: &str,
    client: Option<&str>,
) -> RequestLog {
    let mut l = log(id, ts_ms, provider.unwrap_or("x"), 200, 0.1);
    l.provider = provider.map(Into::into);
    l.model = provider.map(|_| model.to_string());
    l.client = client.map(Into::into);
    l
}

#[test]
fn summary_cache_percentiles_rates_and_insights() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    let mut logs = Vec::new();
    // groq: 6 fast successes; anthropic: 8 slower successes, one fallback, one error;
    // openai: 2 very fast (below the sample minimum for "fastest").
    for i in 0..6 {
        let mut l = varied(&format!("g{i}"), t, Some("groq"), "kimi", Some("codex"));
        l.latency_ms = 200 + i * 10;
        logs.push(l);
    }
    for i in 0..8 {
        let mut l = varied(
            &format!("a{i}"),
            t,
            Some("anthropic"),
            "sonnet",
            Some("claude-code"),
        );
        l.latency_ms = 1000 + i * 100;
        l.saved_usd = 0.5;
        logs.push(l);
    }
    logs[6].attempts = 2;
    let mut err = varied("a-err", t, Some("anthropic"), "sonnet", Some("claude-code"));
    err.status = 529;
    err.latency_ms = 50_000;
    logs.push(err);
    for i in 0..2 {
        let mut l = varied(&format!("o{i}"), t, Some("openai"), "gpt", None);
        l.latency_ms = 10;
        logs.push(l);
    }
    s.insert_requests(&logs).unwrap();

    let (st, ins) = s.summary_since(t - 1000).unwrap();
    assert_eq!(st.requests, 17);
    assert_eq!(st.errors, 1);
    assert_eq!(st.fallbacks, 1);
    assert_eq!(st.cache_read_tokens, 17 * 3);
    assert_eq!(st.cache_write_tokens, 17 * 4);
    assert_eq!(st.cached_tokens, 17 * 7);
    assert!((st.error_rate - 1.0 / 17.0).abs() < 1e-9);
    assert!((st.fallback_rate - 1.0 / 17.0).abs() < 1e-9);
    // 16 successes sorted: 10,10,200..250,1000..1700 → p50 = 8th = 250, p95 = 16th = 1700.
    assert_eq!(st.p50_latency_ms, 250);
    assert_eq!(st.p95_latency_ms, 1700);
    assert_eq!(st.by_provider[0].provider, "anthropic");
    assert_eq!(st.by_provider[0].requests, 9);

    let fastest = ins.fastest_provider.unwrap();
    assert_eq!(fastest.key, "groq");
    assert_eq!(fastest.p50_ms, Some(220));
    let used = ins.most_used_provider.unwrap();
    assert_eq!((used.key.as_str(), used.requests), ("anthropic", 9));
    assert!((used.share - 9.0 / 17.0).abs() < 1e-9);
    let model = ins.most_used_model.unwrap();
    assert_eq!(model.key, "sonnet");
    assert_eq!(model.provider.as_deref(), Some("anthropic"));
    assert_eq!(ins.most_used_client.unwrap().key, "claude-code");
    let saver = ins.biggest_saver.unwrap();
    assert_eq!(saver.key, "claude-code");
    assert!((saver.saved_usd - (8.0 * 0.5 + 0.01)).abs() < 1e-9);

    let (empty, none) = s.summary_since(t + 1_000_000).unwrap();
    assert_eq!(empty, Stats::default());
    assert_eq!(none, Insights::default());
}

#[test]
fn breakdown_by_each_dimension() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    let mut a = varied("1", t, Some("anthropic"), "sonnet", Some("claude-code"));
    a.latency_ms = 300;
    let mut b = varied("2", t, Some("anthropic"), "sonnet", Some("claude-code"));
    b.latency_ms = 100;
    let mut c = varied("3", t, Some("openai"), "gpt", Some("codex"));
    c.profile = None;
    let mut d = varied("4", t, None, "", None);
    d.status = 400;
    s.insert_requests(&[a, b, c, d]).unwrap();

    let rows = s.breakdown_since(t - 1000, Dimension::Provider).unwrap();
    let keys: Vec<_> = rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, vec!["anthropic", "openai", "unrouted"]);
    assert_eq!(rows[0].requests, 2);
    assert_eq!(rows[0].input, 2000);
    assert_eq!(rows[0].output, 100);
    assert_eq!(rows[0].cached, 14);
    assert_eq!(rows[0].saved_tokens, 20);
    assert_eq!(rows[0].p50_ms, Some(100));
    assert_eq!(rows[2].errors, 1);
    assert_eq!(rows[2].p50_ms, None);

    let rows = s.breakdown_since(t - 1000, Dimension::Model).unwrap();
    assert_eq!(rows[0].key, "sonnet");
    assert_eq!(rows[0].provider.as_deref(), Some("anthropic"));
    assert_eq!(rows[0].p50_ms, Some(100));

    let rows = s.breakdown_since(t - 1000, Dimension::Client).unwrap();
    let keys: Vec<_> = rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, vec!["claude-code", "codex", "unknown"]);

    let rows = s.breakdown_since(t - 1000, Dimension::Profile).unwrap();
    let keys: Vec<_> = rows.iter().map(|r| (r.key.as_str(), r.requests)).collect();
    assert_eq!(keys, vec![("balanced", 3), ("direct", 1)]);
    assert!(s
        .breakdown_since(t + 1_000_000, Dimension::Model)
        .unwrap()
        .is_empty());
    assert_eq!(Dimension::parse("client"), Some(Dimension::Client));
    assert_eq!(Dimension::parse("nope"), None);
}

#[test]
fn routes_group_client_provider_model() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    let a = varied(
        "1",
        t - 50,
        Some("anthropic"),
        "sonnet",
        Some("claude-code"),
    );
    let mut b = varied("2", t, Some("anthropic"), "sonnet", Some("claude-code"));
    b.attempts = 3;
    b.status = 502;
    let c = varied("3", t, Some("openai"), "gpt", None);
    let old = varied("4", t - 3_600_000, Some("openai"), "gpt", None);
    s.insert_requests(&[a, b, c, old]).unwrap();
    let r = s.routes_since(t - 60_000).unwrap();
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].client, "claude-code");
    assert_eq!(r[0].provider.as_deref(), Some("anthropic"));
    assert_eq!(r[0].requests, 2);
    assert_eq!(r[0].errors, 1);
    assert_eq!(r[0].fallbacks, 1);
    assert_eq!(r[0].tokens, 2 * 1050);
    assert_eq!(r[0].last_seen_ms, t);
    assert_eq!(r[1].client, "unknown");
}

#[test]
fn hourly_and_daily_timelines() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    let hour = 3_600_000;
    let start = t - (t % hour) - 2 * hour;
    s.insert_requests(&[
        log("a", start + 10, "openai", 200, 1.0),
        log("b", start + hour + 5, "openai", 500, 0.0),
        log("c", start + hour + 6, "openai", 200, 2.0),
        log("d", start - 1, "openai", 200, 9.0),
    ])
    .unwrap();
    let h = s.hourly_series(start, 3).unwrap();
    assert_eq!(h.len(), 3);
    assert_eq!(h[0].ts_ms, start);
    assert_eq!(h[0].requests, 1);
    assert_eq!(h[1].requests, 2);
    assert_eq!(h[1].errors, 1);
    assert_eq!(h[1].cached_tokens, 14);
    assert!((h[1].cost_usd - 2.0).abs() < 1e-9);
    assert_eq!(h[2].requests, 0);
    assert!(s.hourly_series(start, 0).unwrap().is_empty());

    let d = s.daily_timeline(analytics::window_start(7)).unwrap();
    assert_eq!(d.len(), 7);
    assert!(d.windows(2).all(|w| w[0].ts_ms < w[1].ts_ms));
    assert_eq!(d.iter().map(|p| p.requests).sum::<u64>(), 4);
    assert!(s.first_day().unwrap().is_some());
    assert!(Store::open_in_memory()
        .unwrap()
        .first_day()
        .unwrap()
        .is_none());
}

#[test]
fn percentile_nearest_rank() {
    assert_eq!(analytics::percentile(&mut [], 0.5), None);
    assert_eq!(analytics::percentile(&mut [7], 0.95), Some(7));
    let mut v: Vec<u64> = (1..=100).rev().collect();
    assert_eq!(analytics::percentile(&mut v, 0.5), Some(50));
    assert_eq!(analytics::percentile(&mut v, 0.95), Some(95));
}

/// `cargo test --release -p hub-store -- --ignored perf_` : 100k rows, each
/// analytics query must answer in < 50 ms.
#[test]
#[ignore = "benchmark; run in release with --ignored"]
fn perf_analytics_100k_rows() {
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("bench.db")).unwrap();
    let t = now_ms();
    // Realistic shape: a handful of tools, each mostly on one profile, and
    // each profile routing to a few provider/model targets (≈ 30 routes).
    let clients = [
        (Some("claude-code"), Some("balanced")),
        (Some("claude-code"), Some("balanced")),
        (Some("claude-code"), Some("best")),
        (Some("codex"), None),
        (Some("codex"), Some("cheap")),
        (Some("cline"), Some("cheap")),
        (Some("opencode"), Some("balanced")),
        (None, None),
    ];
    let targets = |profile: Option<&str>, r: u64| -> (&'static str, &'static str) {
        match (profile, r % 10) {
            (Some("balanced"), 0..=6) => ("anthropic", "claude-sonnet-4-5"),
            (Some("balanced"), 7 | 8) => ("openrouter", "deepseek-chat-v3.1"),
            (Some("balanced"), _) => ("ollama", "qwen2.5-coder:14b"),
            (Some("best"), 0..=7) => ("anthropic", "claude-opus-4-5"),
            (Some("best"), _) => ("openai", "gpt-5"),
            (Some("cheap"), 0..=5) => ("openrouter", "qwen3-coder"),
            (Some("cheap"), _) => ("groq", "kimi-k2"),
            (_, 0..=5) => ("openai", "gpt-5-codex"),
            (_, _) => ("gemini", "gemini-2.5-pro"),
        }
    };
    let n = 100_000i64;
    let span = 30 * 86_400_000i64;
    let mut seed = 7u64;
    let mut next = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        seed >> 33
    };
    let logs: Vec<RequestLog> = (0..n)
        .map(|i| {
            let mut l = log(
                &format!("r{i:06}"),
                t - span + i * (span / n),
                "x",
                200,
                0.002,
            );
            let (client, profile) = clients[(next() % clients.len() as u64) as usize];
            let (provider, model) = targets(profile, next());
            l.provider = Some(provider.into());
            l.model = Some(model.into());
            l.client = client.map(Into::into);
            l.profile = profile.map(Into::into);
            l.latency_ms = 200 + next() % 9000;
            if next() % 37 == 0 {
                l.status = 502;
            }
            if next() % 13 == 0 {
                l.attempts = 2;
            }
            l
        })
        .collect();
    let ins = Instant::now();
    s.insert_requests(&logs).unwrap();
    eprintln!("insert 100k: {:?}", ins.elapsed());

    let month = t - span - 1;
    let today = t - 86_400_000;
    let mut worst = std::time::Duration::ZERO;
    let mut time = |name: &str, f: &dyn Fn()| {
        f(); // warm the page cache and statement cache
        let start = Instant::now();
        f();
        let e = start.elapsed();
        eprintln!("{name:<28} {e:?}");
        worst = worst.max(e);
    };
    time("summary 30d", &|| {
        let (st, _) = s.summary_since(month).unwrap();
        assert_eq!(st.requests, 100_000);
    });
    time("summary 24h", &|| {
        s.summary_since(today).unwrap();
    });
    for d in [
        Dimension::Provider,
        Dimension::Model,
        Dimension::Client,
        Dimension::Profile,
    ] {
        time(&format!("breakdown 30d {d:?}"), &|| {
            assert!(!s.breakdown_since(month, d).unwrap().is_empty());
        });
    }
    time("routes 15m", &|| {
        s.routes_since(t - 900_000).unwrap();
    });
    time("daily timeline 30d", &|| {
        assert_eq!(
            s.daily_timeline(analytics::window_start(31)).unwrap().len(),
            31
        );
    });
    time("hourly series 24h", &|| {
        s.hourly_series(t - 86_400_000, 24).unwrap();
    });
    time("daily_series 30d", &|| {
        s.daily_series(30).unwrap();
    });
    if !cfg!(debug_assertions) {
        assert!(
            worst.as_millis() < 50,
            "slowest analytics query took {worst:?}"
        );
    }
}

#[test]
fn rollup_tracks_replace_prune_and_backfills_v1_databases() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    s.insert_request(&log("1", t, "openai", 200, 1.0)).unwrap();
    // Re-inserting the same id replaces the row: counted once.
    s.insert_request(&log("1", t, "openai", 200, 3.0)).unwrap();
    s.insert_request(&log("old", t - 5 * 86_400_000, "openai", 200, 9.0))
        .unwrap();
    let st = s.stats_since(0).unwrap();
    assert_eq!(st.requests, 2);
    assert!((st.cost_usd - 12.0).abs() < 1e-9);
    s.prune_older_than(t - 86_400_000).unwrap();
    let st = s.stats_since(0).unwrap();
    assert_eq!(st.requests, 1);
    assert!((st.cost_usd - 3.0).abs() < 1e-9);
    // A since inside an hour: the partial hour comes from the ledger.
    let st = s.stats_since(t).unwrap();
    assert_eq!(st.requests, 1);
    assert_eq!(s.stats_since(t + 1).unwrap().requests, 0);

    // A v1 database gets its rollup backfilled by the v2 migration.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("v1.db");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(store::MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute(
            "INSERT INTO requests (id, ts_ms, day, client_format, requested_model, provider,
                                   status, stream, latency_ms, input_tokens, cost_usd)
             VALUES ('a', ?1, ?2, 'openai-chat', 'm', 'openai', 200, 0, 120, 500, 0.25)",
            rusqlite::params![t, store::local_day(t)],
        )
        .unwrap();
    }
    let s = Store::open(&db).unwrap();
    let st = s.stats_since(0).unwrap();
    assert_eq!(st.requests, 1);
    assert_eq!(st.input_tokens, 500);
    assert_eq!(st.p50_latency_ms, 120);
    assert_eq!(s.daily_series(1).unwrap()[0].requests, 1);
}

#[test]
fn viewer_token_is_optional_and_never_a_privileged_credential() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut cfg = Config::load_or_create(&path).unwrap();
    assert!(cfg.viewer_token.is_none(), "sharing is off by default");
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("viewer_token"));
    assert!(cfg.ensure_viewer_token());
    assert!(!cfg.ensure_viewer_token());
    let t = cfg.viewer_token.clone().unwrap();
    assert!(t.starts_with(VIEWER_TOKEN_PREFIX));
    assert_eq!(t.len(), VIEWER_TOKEN_PREFIX.len() + 32);
    assert!(cfg.add_view_host("https://Abc-Def.trycloudflare.com/"));
    assert!(!cfg.add_view_host("abc-def.trycloudflare.com:443"));
    cfg.save(&path).unwrap();
    let back = Config::load_or_create(&path).unwrap();
    assert_eq!(back.viewer_token.as_deref(), Some(t.as_str()));
    assert_eq!(
        back.view_hosts,
        vec!["abc-def.trycloudflare.com".to_string()]
    );
    // A viewer token equal to the admin token is dropped on load.
    let mut bad = back.clone();
    bad.viewer_token = Some(bad.admin_token.clone());
    bad.save(&path).unwrap();
    assert!(Config::load_or_create(&path)
        .unwrap()
        .viewer_token
        .is_none());
}

#[test]
fn host_normalisation() {
    assert_eq!(
        normalize_host("https://user@Hub.Example.:8443/x?y"),
        "hub.example"
    );
    assert_eq!(normalize_host("[::1]:80"), "::1");
    assert_eq!(normalize_host("host.ts.net"), "host.ts.net");
}

#[test]
fn billing_column_roundtrips_and_bridges_default_off() {
    let s = Store::open_in_memory().unwrap();
    let mut l = log("sub1", now_ms(), "claude-cli", 200, 0.0);
    l.billing = Some(crate::BILLING_SUBSCRIPTION.into());
    s.insert_request(&l).unwrap();
    s.insert_request(&log("api1", now_ms() + 1, "openai", 200, 0.5))
        .unwrap();
    let rows = s.recent_requests(10).unwrap();
    let sub = rows.iter().find(|r| r.id == "sub1").unwrap();
    assert_eq!(sub.billing.as_deref(), Some("subscription"));
    assert_eq!(sub.cost_usd, 0.0);
    assert!(rows
        .iter()
        .find(|r| r.id == "api1")
        .unwrap()
        .billing
        .is_none());
    // Serialized logs omit billing for API requests.
    let v = serde_json::to_value(rows.iter().find(|r| r.id == "api1").unwrap()).unwrap();
    assert!(v.get("billing").is_none());

    let cfg = Config::parse("").unwrap();
    assert!(cfg.bridges.is_empty());
    assert!(
        !cfg.bridge("claude-cli").enabled,
        "bridges are off by default"
    );
    let cfg = Config::parse(
        "[bridges.claude-cli]\nenabled = true\nmax_concurrency = 1\ntools = \"ignore\"\n",
    )
    .unwrap();
    let b = cfg.bridge("claude-cli");
    assert!(b.enabled);
    assert_eq!(b.max_concurrency, 1);
    assert_eq!(b.tools, hub_bridge::ToolsPolicy::Ignore);
    assert_eq!(b.timeout_secs, hub_bridge::DEFAULT_TIMEOUT_SECS);
    let text = toml::to_string_pretty(&cfg).unwrap();
    assert_eq!(Config::parse(&text).unwrap().bridge("claude-cli"), b);
}

// ------------------------------------------------------------- v3 (ADR-008)

fn key(id: &str, user: Option<&str>) -> ApiKey {
    ApiKey {
        id: id.into(),
        name: format!("name-{id}"),
        user_id: user.map(str::to_string),
        prefix: "sk-hub-u-abcd".into(),
        limits: KeyLimits {
            daily_tokens: Some(1000),
            models: vec!["hub/*".into()],
            ..Default::default()
        },
        expires_at_ms: None,
        revoked_at_ms: None,
        created_at_ms: now_ms(),
        last_used_ms: None,
    }
}

#[test]
fn migration_v2_to_v3_keeps_data_and_adds_tables() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("v2.db");
    let t = now_ms();
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(store::MIGRATIONS[0]).unwrap();
        conn.execute_batch(store::MIGRATIONS[1]).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
        conn.execute(
            "INSERT INTO requests (id, ts_ms, day, client_format, requested_model, provider,
                                   status, stream, latency_ms, input_tokens, cost_usd)
             VALUES ('a', ?1, ?2, 'openai-chat', 'm', 'openai', 200, 0, 120, 500, 0.25)",
            rusqlite::params![t, store::local_day(t)],
        )
        .unwrap();
    }
    let s = Store::open(&db).unwrap();
    let old = s.recent_requests(10).unwrap();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].key_id, None);
    assert_eq!(s.stats_since(0).unwrap().requests, 1);
    // New tables work.
    let u = s
        .create_user("usr_1", "Alice", UserRole::User, "$argon2id$x", t)
        .unwrap();
    assert_eq!(u.username, "Alice");
    s.insert_key(&key("key_1", Some("usr_1")), "hash1").unwrap();
    let mut l = log("b", t, "openai", 200, 0.5);
    l.key_id = Some("key_1".into());
    s.insert_request(&l).unwrap();
    let usage = s.key_usage_since_day(&store::local_day(t)).unwrap();
    assert_eq!(usage["key_1"].requests, 1);
    assert_eq!(usage["key_1"].tokens(), 1050);
    let v: i64 = rusqlite::Connection::open(&db)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, store::MIGRATIONS.len() as i64);
}

#[test]
fn migration_from_prerelease_bridge_v3_applies_remote_access() {
    // Pre-release CLI-bridge builds stored `billing` as schema v3 (before ADR-008 took v3).
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("bridge-v3.db");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(store::MIGRATIONS[0]).unwrap();
        conn.execute_batch(store::MIGRATIONS[1]).unwrap();
        conn.execute_batch("ALTER TABLE requests ADD COLUMN billing TEXT;")
            .unwrap();
        conn.pragma_update(None, "user_version", 3).unwrap();
    }
    let s = Store::open(&db).unwrap();
    let t = now_ms();
    s.create_user("u1", "bob", UserRole::User, "h", t).unwrap();
    let mut l = log("b", t, "claude-cli", 200, 0.0);
    l.billing = Some(crate::BILLING_SUBSCRIPTION.into());
    l.key_id = Some("k1".into());
    s.insert_request(&l).unwrap();
    let r = &s.recent_requests(1).unwrap()[0];
    assert_eq!(r.billing.as_deref(), Some("subscription"));
    assert_eq!(r.key_id.as_deref(), Some("k1"));
    drop(s);
    let v: i64 = rusqlite::Connection::open(&db)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, store::MIGRATIONS.len() as i64);
}

#[test]
fn users_lockout_sessions_and_cascade() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    s.create_user("own", "owner", UserRole::Owner, "h0", t)
        .unwrap();
    // Only one owner; usernames are case-insensitive unique.
    assert!(s
        .create_user("own2", "boss", UserRole::Owner, "h", t)
        .is_err());
    s.create_user("u1", "bob", UserRole::User, "h1", t).unwrap();
    assert!(s.create_user("u2", "BOB", UserRole::User, "h", t).is_err());
    assert_eq!(s.owner().unwrap().unwrap().id, "own");
    let (u, h) = s.user_credentials("BoB").unwrap().unwrap();
    assert_eq!((u.id.as_str(), h.as_str()), ("u1", "h1"));
    assert_eq!(s.find_user("bob").unwrap().id, "u1");
    assert_eq!(s.find_user("u1").unwrap().username, "bob");
    // Users serialise without credentials.
    let j = serde_json::to_string(&u).unwrap();
    assert!(!j.contains("h1") && !j.contains("failed"), "{j}");

    // Lockout backoff.
    for i in 1..LOCKOUT_AFTER {
        let f = s.record_login_failure("u1", t).unwrap();
        assert_eq!(f.failed_logins, i);
        assert_eq!(f.locked_until_ms, 0);
    }
    let f = s.record_login_failure("u1", t).unwrap();
    assert_eq!(f.locked_until_ms, t + LOCKOUT_BASE_MS);
    let f = s.record_login_failure("u1", t).unwrap();
    assert_eq!(f.locked_until_ms, t + 2 * LOCKOUT_BASE_MS);
    assert_eq!(lockout_ms(60), LOCKOUT_MAX_MS);
    s.record_login_success("u1", t).unwrap();
    assert_eq!(s.get_user("u1").unwrap().locked_until_ms, 0);

    // Sessions end on password change and on disable.
    let sess = Session {
        user_id: "u1".into(),
        csrf: "c".into(),
        created_at_ms: t,
        expires_at_ms: t + 1000,
        last_seen_ms: t,
    };
    s.create_session("sh1", &sess, Some("1.2.3.4"), None)
        .unwrap();
    assert_eq!(s.session("sh1").unwrap().unwrap().1.id, "u1");
    s.set_password("u1", "h9").unwrap();
    assert!(s.session("sh1").unwrap().is_none());
    s.create_session("sh2", &sess, None, None).unwrap();
    s.set_user_disabled("u1", true).unwrap();
    assert!(s.session("sh2").unwrap().is_none());
    assert!(s.get_user("u1").unwrap().disabled);
    // Expired/idle sessions are pruned.
    s.create_session("sh3", &sess, None, None).unwrap();
    assert_eq!(s.prune_sessions(t + 2000, 3_600_000).unwrap(), 1);

    // TOTP steps are single-use.
    s.set_totp_enabled("own", true).unwrap();
    assert!(s.consume_totp_step("own", 100).unwrap());
    assert!(!s.consume_totp_step("own", 100).unwrap());
    assert!(!s.consume_totp_step("own", 99).unwrap());
    assert!(s.consume_totp_step("own", 101).unwrap());

    // Deleting a user deletes their keys.
    s.insert_key(&key("k1", Some("u1")), "hk1").unwrap();
    s.insert_key(&key("k2", None), "hk2").unwrap();
    assert_eq!(s.list_keys(Some("u1")).unwrap().len(), 1);
    s.delete_user("u1").unwrap();
    assert!(s.key_by_hash("hk1").unwrap().is_none());
    assert_eq!(s.list_keys(None).unwrap().len(), 1);
}

#[test]
fn keys_revoke_update_usage_and_audit() {
    let s = Store::open_in_memory().unwrap();
    let t = now_ms();
    s.insert_key(&key("k1", None), "hash-k1").unwrap();
    assert!(
        s.insert_key(&key("k1b", None), "hash-k1").is_err(),
        "hash unique"
    );
    let k = s.key_by_hash("hash-k1").unwrap().unwrap();
    assert_eq!(k.limits.daily_tokens, Some(1000));
    assert_eq!(k.limits.models, vec!["hub/*".to_string()]);
    // Keys serialise without the hash.
    assert!(!serde_json::to_string(&k).unwrap().contains("hash-k1"));
    let limits = KeyLimits {
        rpm: Some(5),
        monthly_usd: Some(2.5),
        session_tokens: Some(2_000_000),
        session_usd: Some(3.5),
        ..Default::default()
    };
    s.update_key("k1", "renamed", &limits, Some(t + 1)).unwrap();
    let k = s.get_key("k1").unwrap();
    assert_eq!(
        (k.limits.session_tokens, k.limits.session_usd),
        (Some(2_000_000), Some(3.5))
    );
    assert_eq!(
        (k.name.as_str(), k.limits.rpm, k.expires_at_ms),
        ("renamed", Some(5), Some(t + 1))
    );
    s.revoke_key("k1", t).unwrap();
    s.revoke_key("k1", t + 50).unwrap();
    assert_eq!(s.get_key("k1").unwrap().revoked_at_ms, Some(t));

    // Rollup survives log pruning (quota is never given back).
    let mut l = log("r1", t, "openai", 200, 0.75);
    l.key_id = Some("k1".into());
    s.insert_request(&l).unwrap();
    s.insert_request(&log("r2", t, "openai", 200, 1.0)).unwrap();
    assert_eq!(
        s.recent_requests_for_keys(&["k1".into()], 10)
            .unwrap()
            .len(),
        1
    );
    s.prune_older_than(t + 1).unwrap();
    let u = s.key_usage_since(t - 3_600_000).unwrap();
    assert_eq!(u["k1"].requests, 1);
    assert!((u["k1"].cost_usd - 0.75).abs() < 1e-9);
    let series = s
        .key_daily_series(&["k1".into()], &store::local_day(t))
        .unwrap();
    assert_eq!(series.len(), 1);
    assert_eq!(series[0].1.output_tokens, 50);

    // Audit log.
    for i in 0..3 {
        s.insert_audit(&AuditEntry {
            ts_ms: t + i,
            actor: "owner:alice".into(),
            ip: Some("203.0.113.5".into()),
            action: format!("a{i}"),
            ok: true,
            ..Default::default()
        })
        .unwrap();
    }
    let all = s.list_audit(10, None).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].action, "a2");
    let older = s.list_audit(10, Some(all[0].id)).unwrap();
    assert_eq!(older.len(), 2);
    assert_eq!(s.prune_audit(t + 1).unwrap(), 1);
}

#[test]
fn public_config_roundtrips_and_defaults_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut cfg = Config::load_or_create(&path).unwrap();
    assert!(!cfg.public.enabled, "public access is off by default");
    cfg.public = PublicConfig {
        enabled: true,
        mode: PublicMode::Named,
        hostname: Some("hub.example.com".into()),
        tunnel_id: Some("t1".into()),
        ..Default::default()
    };
    cfg.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("[public]"), "{text}");
    let back = Config::load_or_create(&path).unwrap();
    assert_eq!(back.public, cfg.public);
    let quick = vec!["q.trycloudflare.com".to_string()];
    let hosts: Vec<&str> = back.public.hosts(&quick).collect();
    assert_eq!(hosts, vec!["hub.example.com", "q.trycloudflare.com"]);
}

#[test]
fn prove_tables_roundtrip_and_v5_upgrade() {
    // A v5 database upgrades to v6 with the Prove tables.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("v5.db");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        for m in &store::MIGRATIONS[..5] {
            conn.execute_batch(m).unwrap();
        }
        conn.pragma_update(None, "user_version", 5).unwrap();
    }
    let s = Store::open(&db).unwrap();
    let task = ProveTask {
        id: "t1".into(),
        repo: "/r".into(),
        commit_sha: "abc".into(),
        parent_sha: "def".into(),
        files: 3,
        lines: 40,
        touched_bytes: 9000,
        test_files: vec!["tests/a.rs".into()],
        test_cmd: "cargo test".into(),
        prepare_cmd: Some("cargo fetch".into()),
        verified_at_ms: 1,
        dropped: false,
    };
    assert_eq!(s.upsert_prove_task(&task).unwrap(), task);
    // Re-verification keeps the id and the dropped flag.
    s.set_prove_task_dropped("abc", true).unwrap();
    let again = ProveTask {
        id: "t2".into(),
        lines: 41,
        verified_at_ms: 2,
        ..task.clone()
    };
    let stored = s.upsert_prove_task(&again).unwrap();
    assert_eq!(
        (stored.id.as_str(), stored.lines, stored.dropped),
        ("t1", 41, true)
    );
    assert!(s.set_prove_task_dropped("nope", true).is_err());
    let run = ProveRun {
        id: "run1".into(),
        repo: "/r".into(),
        created_at_ms: 10,
        finished_at_ms: None,
        models: vec!["openai/x".into()],
        tasks: 1,
        budget_usd: 5.0,
        attempt_usd: 1.0,
        key_id: Some("k".into()),
        harness: "h".into(),
        sandbox: "bwrap".into(),
        status: "running".into(),
    };
    s.insert_prove_run(&run).unwrap();
    s.finish_prove_run("run1", "done", 20).unwrap();
    let a = ProveAttempt {
        id: "a1".into(),
        run_id: "run1".into(),
        task_id: "t1".into(),
        model: "openai/x".into(),
        outcome: "pass".into(),
        input_tokens: 100,
        output_tokens: 10,
        cost_usd: 0.01,
        duration_ms: 1000,
        turns: 3,
        requests: 3,
        invalid_reason: None,
        created_at_ms: 15,
    };
    s.insert_prove_attempt(&a).unwrap();
    assert_eq!(s.list_prove_attempts("run1").unwrap(), vec![a]);
    let got = s.get_prove_run("run").unwrap();
    assert_eq!(
        (got.status.as_str(), got.finished_at_ms),
        ("done", Some(20))
    );
    assert_eq!(s.list_prove_runs(5).unwrap().len(), 1);
    let mut l = log("r1", 100, "openai", 200, 0.5);
    l.key_id = Some("k".into());
    s.insert_request(&l).unwrap();
    assert_eq!(s.requests_for_key_since("k", 50).unwrap().len(), 1);
    assert!(s.requests_for_key_since("k", 200).unwrap().is_empty());
}

#[test]
fn prove_config_defaults_are_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut cfg = Config::load_or_create(&path).unwrap();
    assert!(!cfg.prove.allow_paid, "paid runs are off by default");
    assert!(!std::fs::read_to_string(&path).unwrap().contains("[prove]"));
    cfg.prove.allow_paid = true;
    cfg.save(&path).unwrap();
    let back = Config::load_or_create(&path).unwrap();
    assert!(back.prove.allow_paid);
    assert_eq!(back.prove.timeout_secs, 600);
}
