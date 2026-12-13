use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::domain::models::NotificationTrigger;

pub fn dispatch_notifications(app: &AppHandle, triggers: &[NotificationTrigger]) {
    for trig in triggers {
        let _ = app
            .notification()
            .builder()
            .title(&trig.title)
            .body(&trig.body)
            .show();
    }
}
