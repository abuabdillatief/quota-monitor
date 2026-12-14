pub mod commands;
pub mod docker;
pub mod domain;
pub mod notifications;
pub mod providers;
pub mod scheduler;
pub mod storage;
pub mod tray;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use crate::commands::AppState;
use crate::docker::LoginSessionManager;
use crate::providers::agy::AgyAdapter;
use crate::providers::codex::CodexAdapter;
use crate::providers::runner::TokioCommandRunner;
use crate::providers::ProviderRegistry;
use crate::scheduler::MonitorCore;
use crate::storage::sqlite::Database;

fn resolve_db_path(app: &AppHandle) -> PathBuf {
    if let Ok(dir) = app.path().app_data_dir() {
        return dir.join("quota-monitor.db");
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dev.rendra.quota-monitor")
        .join("quota-monitor.db")
}

pub fn trigger_background_refresh(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Some(state) = app.try_state::<AppState>() {
            if let Ok(outcome) = state.core.poll_once().await {
                notifications::dispatch_notifications(&app, &outcome.notifications);
                tray::update_tray_summary(&app, &outcome.state);
                let _ = app.emit("dashboard-updated", &outcome.state);
            }
        }
    });
}

fn spawn_scheduler_loop(app: AppHandle, core: Arc<MonitorCore>) {
    tauri::async_runtime::spawn(async move {
        loop {
            if let Ok(outcome) = core.poll_once().await {
                notifications::dispatch_notifications(&app, &outcome.notifications);
                tray::update_tray_summary(&app, &outcome.state);
                let _ = app.emit("dashboard-updated", &outcome.state);
            }
            let delay = Duration::from_secs(core.current_delay_secs());
            core.wait_for_next_tick(delay).await;
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let db_path = resolve_db_path(app.handle());
            let db = Arc::new(
                Database::open(&db_path).expect("failed to initialize local SQLite database"),
            );
            let settings = db.get_settings().unwrap_or_default();

            let runner = Arc::new(TokioCommandRunner);
            let agy_adapter =
                Arc::new(AgyAdapter::new(runner.clone(), settings.agy_binary_path.clone()));
            let codex_adapter = Arc::new(CodexAdapter::new(
                runner,
                settings.codex_binary_path.clone(),
            ));

            let mut registry = ProviderRegistry::new();
            registry.register(agy_adapter.clone());
            registry.register(codex_adapter.clone());
            let registry = Arc::new(registry);

            let core = Arc::new(MonitorCore::new(db, registry));
            let app_state = AppState {
                core: core.clone(),
                agy_adapter,
                codex_adapter,
                login_sessions: Arc::new(LoginSessionManager::new()),
            };
            app.manage(app_state);

            if let Ok(tray_handles) = tray::setup_tray(app.handle()) {
                app.manage(tray_handles);
            }

            if let Ok(initial) = core.get_dashboard_state() {
                tray::update_tray_summary(app.handle(), &initial);
            }

            spawn_scheduler_loop(app.handle().clone(), core);
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window hides it to the system tray so background monitoring continues.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_dashboard_state,
            commands::refresh_now,
            commands::upsert_account,
            commands::delete_account,
            commands::get_settings,
            commands::update_settings,
            commands::get_provider_capabilities,
            commands::check_docker_status,
            commands::start_container_login,
            commands::start_container_relogin,
            commands::complete_container_login,
            commands::cancel_container_login,
            commands::open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Quota Monitor");
}
