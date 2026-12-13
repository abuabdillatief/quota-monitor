use std::sync::Mutex;

use chrono::{DateTime, Utc};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::domain::models::DashboardState;

pub const TRAY_ID: &str = "quota-monitor-tray";
const MENU_STATUS_ID: &str = "tray_status";
const MENU_NEXT_RESET_ID: &str = "tray_next_reset";
const MENU_REFRESH_ID: &str = "tray_refresh";
const MENU_OPEN_ID: &str = "tray_open";
const MENU_QUIT_ID: &str = "tray_quit";

pub struct TrayHandles {
    pub status_item: Mutex<MenuItem<tauri::Wry>>,
    pub next_reset_item: Mutex<MenuItem<tauri::Wry>>,
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<TrayHandles> {
    let status_item = MenuItem::with_id(
        app,
        MENU_STATUS_ID,
        "Quota Monitor — Starting...",
        false,
        None::<&str>,
    )?;
    let next_reset_item = MenuItem::with_id(
        app,
        MENU_NEXT_RESET_ID,
        "Next reset: —",
        false,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let refresh_item = MenuItem::with_id(app, MENU_REFRESH_ID, "Refresh Now", true, None::<&str>)?;
    let open_item = MenuItem::with_id(app, MENU_OPEN_ID, "Open Dashboard", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT_ID, "Quit Quota Monitor", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &status_item,
            &next_reset_item,
            &sep1,
            &refresh_item,
            &open_item,
            &sep2,
            &quit_item,
        ],
    )?;

    let icon = Image::from_bytes(include_bytes!("../../icons/tray-icon.png"))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon_templated(icon)
        .tooltip("Quota Monitor")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            MENU_OPEN_ID => show_main_window(app),
            MENU_REFRESH_ID => {
                crate::trigger_background_refresh(app.clone());
            }
            MENU_QUIT_ID => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(TrayHandles {
        status_item: Mutex::new(status_item),
        next_reset_item: Mutex::new(next_reset_item),
    })
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn update_tray_summary(app: &AppHandle, state: &DashboardState) {
    let summary_text = if state.summary.total_accounts == 0 {
        if let Some(ref err) = state.summary.last_poll_error {
            format!("Monitor error: {}", truncate(err, 48))
        } else {
            "No accounts detected yet".to_string()
        }
    } else {
        format!(
            "{}/{} available · {} waiting",
            state.summary.available_accounts,
            state.summary.monitored_accounts,
            state.summary.waiting_for_reset_accounts
        )
    };

    let next_reset_text = match &state.summary.next_upcoming_reset {
        Some(nr) => {
            let remaining = format_short_remaining(&nr.reset_at_utc);
            format!(
                "Next reset: {} ({} · {})",
                remaining, nr.account_name, nr.model_group
            )
        }
        None => "Next reset: none scheduled".to_string(),
    };

    if let Some(handles) = app.try_state::<TrayHandles>() {
        if let Ok(item) = handles.status_item.lock() {
            let _ = item.set_text(&summary_text);
        }
        if let Ok(item) = handles.next_reset_item.lock() {
            let _ = item.set_text(&next_reset_text);
        }
    }

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let tooltip = format!("Quota Monitor — {summary_text}");
        let _ = tray.set_tooltip(Some(&tooltip));
    }
}

fn format_short_remaining(iso_utc: &str) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso_utc) else {
        return "unknown".to_string();
    };
    let secs = dt
        .with_timezone(&Utc)
        .signed_duration_since(Utc::now())
        .num_seconds();
    if secs <= 0 {
        return "now".to_string();
    }
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("in {days}d {hours}h")
    } else if hours > 0 {
        format!("in {hours}h {mins}m")
    } else {
        format!("in {mins}m")
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
