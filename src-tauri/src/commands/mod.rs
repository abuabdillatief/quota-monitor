use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};
use tauri_plugin_autostart::ManagerExt;

use crate::domain::models::{
    Account, AccountInput, AppSettings, DashboardState, ProviderCapabilities,
};
use crate::providers::agy::AgyAdapter;
use crate::providers::runner::TokioCommandRunner;
use crate::scheduler::MonitorCore;
use crate::tray::update_tray_summary;

pub struct AppState {
    pub core: Arc<MonitorCore>,
    pub agy_adapter: Arc<AgyAdapter<TokioCommandRunner>>,
}

#[tauri::command]
pub fn get_dashboard_state(state: State<'_, AppState>) -> Result<DashboardState, String> {
    state.core.get_dashboard_state()
}

#[tauri::command]
pub async fn refresh_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DashboardState, String> {
    let outcome = state.core.poll_once().await?;
    crate::notifications::dispatch_notifications(&app, &outcome.notifications);
    update_tray_summary(&app, &outcome.state);
    let _ = app.emit("dashboard-updated", &outcome.state);
    Ok(outcome.state)
}

#[tauri::command]
pub fn upsert_account(
    app: AppHandle,
    state: State<'_, AppState>,
    input: AccountInput,
) -> Result<Account, String> {
    let account = state
        .core
        .db
        .upsert_account(input)
        .map_err(|e| e.to_string())?;
    if let Ok(dash) = state.core.get_dashboard_state() {
        update_tray_summary(&app, &dash);
        let _ = app.emit("dashboard-updated", &dash);
    }
    Ok(account)
}

#[tauri::command]
pub fn delete_account(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
) -> Result<(), String> {
    state
        .core
        .db
        .delete_account(&account_id)
        .map_err(|e| e.to_string())?;
    if let Ok(dash) = state.core.get_dashboard_state() {
        update_tray_summary(&app, &dash);
        let _ = app.emit("dashboard-updated", &dash);
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.core.db.get_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    if let Some(ref custom_path) = settings.agy_binary_path {
        if !custom_path.trim().is_empty() {
            crate::providers::agy::validate_binary_path(custom_path)
                .map_err(|e| e.to_string())?;
        }
    }

    let saved = state
        .core
        .db
        .save_settings(&settings)
        .map_err(|e| e.to_string())?;

    state
        .agy_adapter
        .set_custom_binary_path(saved.agy_binary_path.clone());

    // Apply OS start-at-login preference via tauri-plugin-autostart
    let autostart = app.autolaunch();
    if saved.start_at_login {
        let _ = autostart.enable();
    } else {
        let _ = autostart.disable();
    }

    state.core.notify_wakeup();

    if let Ok(dash) = state.core.get_dashboard_state() {
        update_tray_summary(&app, &dash);
        let _ = app.emit("dashboard-updated", &dash);
    }

    Ok(saved)
}

#[tauri::command]
pub fn get_provider_capabilities(
    state: State<'_, AppState>,
) -> Result<Vec<ProviderCapabilities>, String> {
    Ok(state.core.registry.list_capabilities())
}
