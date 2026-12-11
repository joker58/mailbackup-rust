use std::sync::Arc;

use tauri::{Emitter, Manager};

use mailbackup_runtime::{AppService, ServiceEvent};

const BACKUP_PROGRESS: &str = "backup://progress";
const BACKUP_ERROR: &str = "backup://error";
const BACKUP_ACCOUNT_DONE: &str = "backup://account-done";
const BACKUP_DONE: &str = "backup://done";
const RESTORE_PROGRESS: &str = "restore://progress";
const RESTORE_DONE: &str = "restore://done";
const VERIFY_PROGRESS: &str = "verify://progress";
const VERIFY_DONE: &str = "verify://done";
const SCHEDULE_TRIGGERED: &str = "schedule://triggered";
const APP_LOG: &str = "app://log";

fn event_name(event: &ServiceEvent) -> Option<&'static str> {
    match event {
        ServiceEvent::BackupProgress(_) => Some(BACKUP_PROGRESS),
        ServiceEvent::BackupError { .. } => Some(BACKUP_ERROR),
        ServiceEvent::BackupAccountDone { .. } => Some(BACKUP_ACCOUNT_DONE),
        ServiceEvent::BackupDone { .. } => Some(BACKUP_DONE),
        ServiceEvent::RestoreProgress { .. } => Some(RESTORE_PROGRESS),
        ServiceEvent::RestoreDone { .. } => Some(RESTORE_DONE),
        ServiceEvent::VerifyProgress(_) => Some(VERIFY_PROGRESS),
        ServiceEvent::VerifyDone { .. } => Some(VERIFY_DONE),
        ServiceEvent::ScheduleTriggered { .. } => Some(SCHEDULE_TRIGGERED),
        ServiceEvent::Log { .. } => Some(APP_LOG),
    }
}

/// Bridges the runtime broadcast bus to Tauri window events. The frontend
/// listens with `listen("backup://progress", ...)` etc.
pub fn spawn(app: tauri::AppHandle, service: Arc<AppService>) {
    let mut receiver = service.subscribe();
    let task_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match receiver.recv().await {
                Ok(event) => {
                    if let Some(name) = event_name(&event) {
                        if let Err(error) = task_app.emit(name, &event) {
                            tracing::debug!(%error, name, "emit failed");
                        }
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "UI event bus lagged");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}
