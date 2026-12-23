//! Server mode refuses to start without a secrets key (ADR-010 §6). Its own
//! test binary, because it clears process-wide environment variables.

use hub_server::{start_with_server, ServerOptions};
use hub_store::{Paths, ServerConfig};

#[tokio::test]
async fn server_mode_requires_a_secrets_key() {
    std::env::remove_var(hub_store::SECRETS_KEY_ENV);
    std::env::remove_var(hub_store::SECRETS_KEY_FILE_ENV);
    std::env::set_var("NINEAIHUB_SECRETS", "file");
    let dir = tempfile::tempdir().unwrap();
    let opts = || ServerOptions {
        paths: Paths::under(dir.path()),
        host: Some("127.0.0.1".into()),
        port: Some(0),
    };
    let server = ServerConfig {
        enabled: true,
        public_url: Some("https://hub.example.com".into()),
        trusted_proxies: vec![],
        ..Default::default()
    };
    let err = start_with_server(opts(), Some(server.clone()))
        .await
        .err()
        .expect("must refuse without a key");
    let msg = format!("{err:#}");
    assert!(msg.contains(hub_store::SECRETS_KEY_ENV), "{msg}");
    assert!(!dir.path().join("secrets.json").exists());

    // An invalid key is an error too, never a silent plaintext fallback.
    std::env::set_var(hub_store::SECRETS_KEY_ENV, "too-short");
    let err = start_with_server(opts(), Some(server.clone()))
        .await
        .err()
        .expect("must refuse an invalid key");
    assert!(format!("{err:#}").contains("secrets key"), "{err:#}");

    // With a valid key it starts, and binding a non-loopback address needs no
    // NINEAIHUB_ALLOW_REMOTE (every request is public anyway).
    std::env::set_var(
        hub_store::SECRETS_KEY_ENV,
        "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
    );
    std::env::remove_var(hub_server::ALLOW_REMOTE_ENV);
    let h = start_with_server(
        ServerOptions {
            paths: Paths::under(dir.path()),
            host: Some("0.0.0.0".into()),
            port: Some(0),
        },
        Some(server),
    )
    .await
    .expect("starts with a key");
    assert!(h.state().secrets.is_encrypted());
    h.shutdown().await;
}
