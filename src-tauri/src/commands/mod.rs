use std::sync::Arc;

use tauri::{AppHandle, Emitter, State};
use tauri_plugin_autostart::ManagerExt;
use tokio::process::Command;

use crate::docker::{
    check_docker_status as docker_check_status, remove_container_for_profile,
    resolve_docker_binary, validate_oauth_url, DockerStatus, LoginSessionManager,
    StartedContainerLogin, DOCKER_PROFILE_PREFIX,
};
use crate::domain::models::{
    Account, AccountInput, AppSettings, DashboardState, ProviderCapabilities, DEFAULT_PROVIDER_ID,
};
use crate::providers::agy::AgyAdapter;
use crate::providers::codex::CodexAdapter;
use crate::providers::runner::TokioCommandRunner;
use crate::scheduler::MonitorCore;
use crate::tray::update_tray_summary;

pub struct AppState {
    pub core: Arc<MonitorCore>,
    pub agy_adapter: Arc<AgyAdapter<TokioCommandRunner>>,
    pub codex_adapter: Arc<CodexAdapter<TokioCommandRunner>>,
    pub login_sessions: Arc<LoginSessionManager>,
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
pub async fn delete_account(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
) -> Result<(), String> {
    let existing = state
        .core
        .db
        .get_account(&account_id)
        .map_err(|e| e.to_string())?;

    if let Some(acct) = existing {
        if let Some(ref pref) = acct.profile_ref {
            if pref.starts_with(DOCKER_PROFILE_PREFIX) {
                if let Ok(docker_bin) = resolve_docker_binary(None) {
                    let _ = remove_container_for_profile(&docker_bin, pref).await;
                }
            }
        }
    }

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
    if let Some(ref custom_codex) = settings.codex_binary_path {
        if !custom_codex.trim().is_empty() {
            crate::providers::agy::validate_binary_path(custom_codex)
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
    state
        .codex_adapter
        .set_custom_binary_path(saved.codex_binary_path.clone());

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

#[tauri::command]
pub async fn check_docker_status() -> Result<DockerStatus, String> {
    let docker_bin = resolve_docker_binary(None)?;
    Ok(docker_check_status(&docker_bin).await)
}

#[tauri::command]
pub async fn start_container_login(
    state: State<'_, AppState>,
    provider_id: Option<String>,
) -> Result<StartedContainerLogin, String> {
    let docker_bin = resolve_docker_binary(None)?;
    let provider = provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_PROVIDER_ID);
    state.login_sessions.start_login(&docker_bin, provider).await
}

#[tauri::command]
pub async fn start_container_relogin(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<StartedContainerLogin, String> {
    let account = state
        .core
        .db
        .get_account(&account_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Account not found".to_string())?;

    let profile_ref = account
        .profile_ref
        .as_deref()
        .filter(|p| p.starts_with(DOCKER_PROFILE_PREFIX))
        .ok_or_else(|| {
            "This account is not backed by an isolated Docker container. Run the local CLI login command instead."
                .to_string()
        })?;

    let docker_bin = resolve_docker_binary(None)?;
    state
        .login_sessions
        .start_relogin(&docker_bin, &account.provider_id, profile_ref, account.id)
        .await
}

#[tauri::command]
pub async fn complete_container_login(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    auth_code: Option<String>,
    display_name: Option<String>,
) -> Result<DashboardState, String> {
    let docker_bin = resolve_docker_binary(None)?;
    let completed = state
        .login_sessions
        .complete_login(&docker_bin, &session_id, auth_code.as_deref())
        .await?;

    if let Some(existing_id) = completed.existing_account_id {
        // In-place re-login: preserve display name, notification toggles, and snapshot history
        state
            .core
            .db
            .clear_account_error_and_activate(&existing_id, Some(&completed.email))
            .map_err(|e| e.to_string())?;
    } else {
        let resolved_name = display_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                completed
                    .email
                    .split('@')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&completed.email)
                    .to_string()
            });

        state
            .core
            .db
            .upsert_account(AccountInput {
                id: None,
                provider_id: completed.provider_id.clone(),
                display_name: resolved_name,
                verified_account_id: completed.email.clone(),
                email: Some(completed.email.clone()),
                profile_ref: Some(completed.profile_ref.clone()),
                monitoring_enabled: true,
                notify_on_5h_reset: true,
                notify_on_weekly_reset: true,
                notify_on_available: true,
                notify_on_low_quota: true,
                notify_on_monitoring_error: true,
                notify_on_stale: false,
            })
            .map_err(|e| e.to_string())?;
    }

    // Trigger immediate poll so the dashboard shows live quota right away
    let outcome = state.core.poll_once().await?;
    crate::notifications::dispatch_notifications(&app, &outcome.notifications);
    update_tray_summary(&app, &outcome.state);
    let _ = app.emit("dashboard-updated", &outcome.state);
    Ok(outcome.state)
}

#[tauri::command]
pub async fn cancel_container_login(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), String> {
    let docker_bin = resolve_docker_binary(None)?;
    state
        .login_sessions
        .cancel_login(&docker_bin, &session_id)
        .await
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    validate_oauth_url(&url)?;
    // Security: direct macOS `open` invocation (no shell), strictly allowlisted to Google/OpenAI OAuth URLs
    Command::new("/usr/bin/open")
        .arg(url.trim())
        .spawn()
        .map_err(|e| format!("Failed to open browser: {e}"))?;
    Ok(())
}
