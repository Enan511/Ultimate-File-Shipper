use crate::{
    server,
    state::{AppEvent, Manager, Settings, Snapshot},
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager as TauriManager,
};
use tauri_plugin_notification::NotificationExt;
use uuid::Uuid;

struct DesktopState {
    manager: Manager,
    minimize: AtomicBool,
    quitting: AtomicBool,
}
type CommandResult<T> = Result<T, String>;

#[tauri::command]
async fn get_snapshot(state: tauri::State<'_, DesktopState>) -> CommandResult<Snapshot> {
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn add_paths(
    paths: Vec<String>,
    state: tauri::State<'_, DesktopState>,
) -> CommandResult<Snapshot> {
    state
        .manager
        .add_paths(paths)
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn remove_item(id: Uuid, state: tauri::State<'_, DesktopState>) -> CommandResult<Snapshot> {
    state
        .manager
        .remove_item(id)
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn set_delete_after(
    id: Uuid,
    enabled: bool,
    confirm_path: Option<String>,
    state: tauri::State<'_, DesktopState>,
) -> CommandResult<Snapshot> {
    state
        .manager
        .set_delete(id, enabled, confirm_path)
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn add_library_folders(
    paths: Vec<String>,
    state: tauri::State<'_, DesktopState>,
) -> CommandResult<Snapshot> {
    state
        .manager
        .add_library_folders(paths)
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn remove_library_folder(
    id: Uuid,
    state: tauri::State<'_, DesktopState>,
) -> CommandResult<Snapshot> {
    state
        .manager
        .remove_library_folder(id)
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn scan_library(state: tauri::State<'_, DesktopState>) -> CommandResult<Snapshot> {
    state
        .manager
        .scan_library(None)
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn update_settings(
    settings: Settings,
    state: tauri::State<'_, DesktopState>,
) -> CommandResult<Snapshot> {
    state
        .manager
        .update_settings(settings.clone())
        .await
        .map_err(|error| error.to_string())?;
    state
        .minimize
        .store(settings.minimize_to_tray, Ordering::Release);
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn start_server(state: tauri::State<'_, DesktopState>) -> CommandResult<Snapshot> {
    server::start(state.manager.clone())
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn stop_server(state: tauri::State<'_, DesktopState>) -> CommandResult<Snapshot> {
    server::stop(state.manager.clone())
        .await
        .map_err(|error| error.to_string())?;
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn cancel_transfer(
    id: Uuid,
    state: tauri::State<'_, DesktopState>,
) -> CommandResult<Snapshot> {
    if let Some(transfer) = state
        .manager
        .state
        .read()
        .await
        .transfers
        .iter()
        .find(|transfer| transfer.id == id)
    {
        transfer.cancel.cancel();
    }
    Ok(state.manager.snapshot().await)
}

#[tauri::command]
async fn copy_text(text: String) -> CommandResult<()> {
    if text.len() > 8192 {
        return Err("Clipboard text is too long.".into());
    }
    tokio::task::spawn_blocking(move || {
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(text))
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
fn quit(app: &AppHandle) {
    let state = app.state::<DesktopState>();
    if state.quitting.swap(true, Ordering::AcqRel) {
        return;
    }
    let manager = state.manager.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = server::stop(manager).await;
        app.exit(0);
    });
}

fn background_tasks(app: AppHandle, manager: Manager) {
    let library = manager.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = library.scan_library(None).await {
            tracing::error!(%error, "movie library scan failed");
        }
    });
    let emitter = app.clone();
    let snapshots = manager.clone();
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        loop {
            interval.tick().await;
            if emitter
                .state::<DesktopState>()
                .quitting
                .load(Ordering::Acquire)
            {
                break;
            }
            let _ = emitter.emit("ufs:snapshot", snapshots.snapshot().await);
        }
    });
    let events_app = app.clone();
    let events_manager = manager.clone();
    let mut events = manager.events.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            };
            let _ = events_app.emit("ufs:activity", &event);
            let settings = events_manager.state.read().await.settings.clone();
            if settings.notifications {
                match event {
                    AppEvent::TransferCompleted { name, device } => {
                        let _ = events_app
                            .notification()
                            .builder()
                            .title("Delivery complete")
                            .body(format!("{name} was sent to {device}."))
                            .show();
                    }
                    AppEvent::ClipboardPaths { paths } => {
                        let _ = events_app
                            .notification()
                            .builder()
                            .title("Ready to ship?")
                            .body(format!(
                                "{} copied path(s) found. Open UFS to add them in one click.",
                                paths.len()
                            ))
                            .show();
                    }
                    AppEvent::Notice { message } => {
                        let _ = events_app
                            .notification()
                            .builder()
                            .title("Ultimate File Shipper")
                            .body(message)
                            .show();
                    }
                }
            }
        }
    });
    tauri::async_runtime::spawn(async move {
        let mut last_text = String::new();
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if app.state::<DesktopState>().quitting.load(Ordering::Acquire) {
                break;
            }
            if !manager.state.read().await.settings.clipboard_watch {
                continue;
            }
            if app.get_webview_window("main").is_some_and(|window| {
                window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false)
            }) {
                continue;
            }
            let text = tokio::task::spawn_blocking(|| {
                arboard::Clipboard::new()
                    .ok()
                    .and_then(|mut clipboard| clipboard.get_text().ok())
            })
            .await
            .ok()
            .flatten();
            let Some(text) = text else { continue };
            if text.len() > 32768 || text == last_text {
                continue;
            }
            last_text = text.clone();
            let paths: Vec<String> = text
                .lines()
                .map(|line| line.trim().trim_matches('"'))
                .filter(|line| !line.is_empty())
                .map(String::from)
                .collect();
            if paths.is_empty()
                || paths.len() > 256
                || !paths.iter().all(|path| {
                    let path = std::path::Path::new(path);
                    path.is_absolute() && path.exists()
                })
            {
                continue;
            }
            let _ = manager.events.send(AppEvent::ClipboardPaths { paths });
        }
    });
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ufs=info".into()),
        )
        .init();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // Automated tests must not touch the settings of an installed app.
            let config = match std::env::var_os("UFS_CONFIG_DIR") {
                Some(directory) => directory.into(),
                None => app.path().app_config_dir()?,
            };
            let manager = Manager::new(Some(config.join("settings.json")));
            let minimize = tauri::async_runtime::block_on(async {
                manager.state.read().await.settings.minimize_to_tray
            });
            app.manage(DesktopState {
                manager: manager.clone(),
                minimize: AtomicBool::new(minimize),
                quitting: AtomicBool::new(false),
            });
            let show_item = MenuItem::with_id(app, "show", "Show Dashboard", true, None::<&str>)?;
            let stop_item = MenuItem::with_id(app, "stop", "Stop Server", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &stop_item, &quit_item])?;
            let mut tray = TrayIconBuilder::with_id("ufs-tray")
                .tooltip("Ultimate File Shipper")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show(app),
                    "stop" => {
                        let manager = app.state::<DesktopState>().manager.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = server::stop(manager).await;
                        });
                    }
                    "quit" => quit(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            background_tasks(app.handle().clone(), manager);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.app_handle().state::<DesktopState>();
                if !state.quitting.load(Ordering::Acquire) {
                    api.prevent_close();
                    if state.minimize.load(Ordering::Acquire) {
                        let _ = window.hide();
                    } else {
                        quit(window.app_handle());
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            add_paths,
            remove_item,
            set_delete_after,
            add_library_folders,
            remove_library_folder,
            scan_library,
            update_settings,
            start_server,
            stop_server,
            cancel_transfer,
            copy_text
        ])
        .build(tauri::generate_context!())
        .expect("Unable to start Ultimate File Shipper");
    app.run(|app, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event {
            if !app.state::<DesktopState>().quitting.load(Ordering::Acquire) {
                api.prevent_exit();
                quit(app);
            }
        }
    });
}
