//! 9AIHub desktop shell.
//!
//! Starts the hub server in-process on Tauri's tokio runtime (or attaches to a
//! 9AIHub that `9aihub serve` already runs on the configured port), exposes the
//! connection (base URL, proxy API key, admin token) to the UI via
//! `get_connection`, and lives in the system tray: closing the window hides it,
//! "Quit" exits.

use serde::Serialize;
use std::sync::Mutex;
use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, WindowEvent,
};

/// What the UI needs: the admin token for `/api/*`, and the proxy key it shows
/// on the Connect screen (the one AI tools use on `/v1/*`).
#[derive(Debug, Clone, Serialize)]
pub struct Connection {
    pub base_url: String,
    pub api_key: String,
    pub admin_token: String,
}

/// Server lifecycle as seen by the UI.
#[derive(Debug, Clone)]
enum ServerState {
    Starting,
    Ready(Connection),
    Failed(String),
}

struct HubState(Mutex<ServerState>);

/// Returns `{ base_url, api_key, admin_token }` once the server is reachable.
/// While it is still starting this returns an error; the UI retries.
#[tauri::command]
fn get_connection(state: State<'_, HubState>) -> Result<Connection, String> {
    match &*state.0.lock().map_err(|e| e.to_string())? {
        ServerState::Ready(c) => Ok(c.clone()),
        ServerState::Starting => Err("starting".into()),
        ServerState::Failed(e) => Err(format!("hub server failed to start: {e}")),
    }
}

fn start_server(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let opts = hub_server::ServerOptions {
            paths: hub_store::Paths::resolve(),
            host: None,
            port: None,
        };
        // Run `start` in its own task so a panic inside it is reported instead of
        // silently leaving the UI in "starting" forever.
        let result = tauri::async_runtime::spawn(hub_server::start(opts)).await;
        let next = match result {
            Ok(Ok(handle)) => {
                let conn = Connection {
                    base_url: format!("http://{}", handle.addr),
                    api_key: handle.api_key.clone(),
                    admin_token: handle.admin_token.clone(),
                };
                tracing::info!(url = %conn.base_url, "9AIHub server listening");
                ServerState::Ready(conn)
            }
            Ok(Err(e)) => match attach_running().await {
                Some(conn) => {
                    tracing::info!(url = %conn.base_url, "attached to a running 9AIHub");
                    ServerState::Ready(conn)
                }
                None => {
                    tracing::error!(error = %e, "hub server failed to start");
                    ServerState::Failed(format!("{e:#}"))
                }
            },
            Err(e) => {
                tracing::error!(error = %e, "hub server task panicked");
                ServerState::Failed(e.to_string())
            }
        };
        if let Some(state) = app.try_state::<HubState>() {
            if let Ok(mut s) = state.0.lock() {
                *s = next;
            }
        }
    });
}

/// If the configured port already serves 9AIHub (e.g. `9aihub serve`), use it:
/// both share the same config file, so the keys are read from there.
async fn attach_running() -> Option<Connection> {
    let paths = hub_store::Paths::resolve();
    let cfg = hub_store::Config::load_or_create(&paths.config_file).ok()?;
    let base_url = hub_server::local_base_url(&cfg);
    if !hub_server::is_9aihub_at(&base_url).await {
        return None;
    }
    Some(Connection {
        base_url,
        api_key: cfg.api_key,
        admin_token: cfg.admin_token,
    })
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open 9AIHub", true, None::<&str>)?;
    // TODO: wire to a hub-server pause switch once the server exposes one.
    let pause = MenuItem::with_id(app, "pause", "Pause routing", false, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit 9AIHub", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause, &sep, &quit])?;

    let icon = Image::from_bytes(include_bytes!("../icons/tray.png"))?;
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip("9AIHub")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(HubState(Mutex::new(ServerState::Starting)))
        .invoke_handler(tauri::generate_handler![get_connection])
        .setup(|app| {
            start_server(app.handle());
            build_tray(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the router running in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building 9AIHub");

    app.run(|app, event| {
        // macOS: clicking the Dock icon re-opens the hidden window.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = event {
            show_main(app);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (app, event);
    });
}
