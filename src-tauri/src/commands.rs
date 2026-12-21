use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use chrono::Local;
use mailbackup_core::{
    AccountDraft, AccountId, AccountView, AppInfo, ArchiveExport, ArchiveExportRequest,
    ArchiveFolderSummary, ArchiveMessageDetail, ArchiveQuery, ArchiveSearchPage, BackupRun,
    DataKind, RestoreJob, RestoreRequest, RetentionRule, RunDetails, SecretKind, SecretPresence,
    Settings, Snapshot, TestResult, VerifyReport,
};
use mailbackup_runtime::{ActiveRun, AppService, ImportReport};

use crate::dashboard_export::{write_xlsx, DashboardRow};
use crate::state::DesktopState;

fn error(error: impl ToString) -> String {
    error.to_string()
}

#[tauri::command]
pub async fn get_app_info(state: State<'_, DesktopState>) -> Result<AppInfo, String> {
    Ok(state.service.app_info().await)
}

#[tauri::command]
pub async fn list_accounts(state: State<'_, DesktopState>) -> Result<Vec<AccountView>, String> {
    state.service.list_accounts().await.map_err(error)
}

#[tauri::command]
pub async fn get_account(
    state: State<'_, DesktopState>,
    account_id: AccountId,
) -> Result<AccountView, String> {
    state.service.account(account_id).await.map_err(error)
}

#[tauri::command]
pub async fn save_account(
    state: State<'_, DesktopState>,
    draft: AccountDraft,
) -> Result<AccountView, String> {
    state
        .service
        .clone()
        .save_account(draft)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn delete_account(
    state: State<'_, DesktopState>,
    account_id: AccountId,
    delete_archive: bool,
) -> Result<(), String> {
    state
        .service
        .clone()
        .delete_account(account_id, delete_archive)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn set_secret(
    state: State<'_, DesktopState>,
    account_id: AccountId,
    kind: SecretKind,
    value: Option<String>,
) -> Result<SecretPresence, String> {
    state
        .service
        .set_secret(account_id, kind, value)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn test_connection(
    state: State<'_, DesktopState>,
    account_id: AccountId,
    kinds: Vec<DataKind>,
) -> Result<Vec<TestResult>, String> {
    state
        .service
        .test_connection(account_id, kinds)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn import_accounts(
    state: State<'_, DesktopState>,
    content: String,
) -> Result<ImportReport, String> {
    state.service.import_accounts(&content).await.map_err(error)
}

#[tauri::command]
pub async fn export_template(state: State<'_, DesktopState>) -> Result<String, String> {
    Ok(state.service.export_template())
}

#[tauri::command]
pub async fn export_restore_template(state: State<'_, DesktopState>) -> Result<String, String> {
    Ok(state.service.export_restore_template())
}

#[tauri::command]
pub async fn get_settings(state: State<'_, DesktopState>) -> Result<Settings, String> {
    Ok(state.service.settings().await)
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, DesktopState>,
    settings: Settings,
) -> Result<Settings, String> {
    state
        .service
        .clone()
        .save_settings(settings)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn app_lock_status(state: State<'_, DesktopState>) -> Result<bool, String> {
    Ok(state.service.app_lock_status().await)
}

#[tauri::command]
pub async fn configure_app_lock(
    state: State<'_, DesktopState>,
    enabled: bool,
    timeout_minutes: u32,
    password: Option<String>,
) -> Result<Settings, String> {
    state
        .service
        .configure_app_lock(enabled, timeout_minutes, password)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn verify_app_lock(
    state: State<'_, DesktopState>,
    password: String,
) -> Result<bool, String> {
    state
        .service
        .verify_app_lock_password(&password)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn get_disk_space(state: State<'_, DesktopState>) -> Result<DiskSpace, String> {
    let settings = state.service.settings().await;
    let space = mailbackup_runtime::disk::disk_space(&settings.archive_dir).map_err(error)?;
    Ok(DiskSpace {
        total_bytes: space.total_bytes,
        free_bytes: space.free_bytes,
        available_bytes: space.available_bytes,
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpace {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub available_bytes: u64,
}

#[tauri::command]
pub async fn export_dashboard_xlsx(state: State<'_, DesktopState>) -> Result<String, String> {
    let mut accounts = state.service.list_accounts().await.map_err(error)?;
    accounts.sort_by(|left, right| left.account.email.cmp(&right.account.email));
    let rows = accounts
        .into_iter()
        .map(|view| DashboardRow {
            email: view.account.email,
            messages: view.mail.count,
            bytes: view.mail.bytes,
            last_backup: view
                .mail
                .last_backup_at
                .map(|value| {
                    value
                        .with_timezone(&Local)
                        .format("%d.%m.%Y %H:%M")
                        .to_string()
                })
                .unwrap_or_default(),
            imap_host: view.account.imap.host,
            imap_port: view.account.imap.port,
            calendars: view.account.caldav.url,
            contacts: view.account.carddav.url,
            files: view.account.webdav.url,
        })
        .collect::<Vec<_>>();
    let dir = std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .map(|path| path.join("Downloads"))
        .unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&dir).map_err(error)?;
    let path = dir.join(format!(
        "MailBackup-Dashboard-{}.xlsx",
        Local::now().format("%Y%m%d-%H%M%S")
    ));
    let target = path.clone();
    tokio::task::spawn_blocking(move || write_xlsx(&rows, &target))
        .await
        .map_err(error)??;
    Ok(path.display().to_string())
}

#[tauri::command]
pub async fn start_backup(
    state: State<'_, DesktopState>,
    account_ids: Vec<AccountId>,
) -> Result<String, String> {
    state
        .service
        .clone()
        .start_backup(account_ids, mailbackup_core::RunTrigger::Manual)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn stop_backup(state: State<'_, DesktopState>, run_id: String) -> Result<bool, String> {
    state.service.stop_backup(&run_id).await.map_err(error)
}

#[tauri::command]
pub async fn active_runs(state: State<'_, DesktopState>) -> Result<Vec<ActiveRun>, String> {
    Ok(state.service.active_runs().await)
}

#[tauri::command]
pub async fn list_runs(
    state: State<'_, DesktopState>,
    limit: i64,
) -> Result<Vec<BackupRun>, String> {
    state.service.list_runs(limit).await.map_err(error)
}

#[tauri::command]
pub async fn run_details(
    state: State<'_, DesktopState>,
    run_id: String,
) -> Result<RunDetails, String> {
    state.service.run_details(&run_id).await.map_err(error)
}

#[tauri::command]
pub async fn list_snapshots(
    state: State<'_, DesktopState>,
    account_id: AccountId,
) -> Result<Vec<Snapshot>, String> {
    state.service.snapshots(account_id).await.map_err(error)
}

#[tauri::command]
pub async fn start_restore(
    state: State<'_, DesktopState>,
    request: RestoreRequest,
) -> Result<String, String> {
    state
        .service
        .clone()
        .start_restore(request)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn start_restore_batch(
    state: State<'_, DesktopState>,
    content: String,
) -> Result<Vec<String>, String> {
    state
        .service
        .clone()
        .start_restore_batch(&content)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn stop_restore(state: State<'_, DesktopState>, job_id: String) -> Result<bool, String> {
    state.service.stop_restore(&job_id).await.map_err(error)
}

#[tauri::command]
pub async fn list_restore_jobs(
    state: State<'_, DesktopState>,
    limit: i64,
) -> Result<Vec<RestoreJob>, String> {
    state.service.restore_jobs(limit).await.map_err(error)
}

#[tauri::command]
pub async fn get_restore_job(
    state: State<'_, DesktopState>,
    job_id: String,
) -> Result<Option<RestoreJob>, String> {
    state.service.restore_job(&job_id).await.map_err(error)
}

#[tauri::command]
pub async fn start_verify(
    state: State<'_, DesktopState>,
    account_ids: Vec<AccountId>,
    include_files: bool,
) -> Result<String, String> {
    state
        .service
        .clone()
        .start_verify(account_ids, include_files)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn list_verify_runs(
    state: State<'_, DesktopState>,
    limit: i64,
) -> Result<Vec<VerifyReport>, String> {
    state.service.verify_runs(limit).await.map_err(error)
}

#[tauri::command]
pub async fn get_verify_report(
    state: State<'_, DesktopState>,
    run_id: String,
) -> Result<VerifyReport, String> {
    state.service.verify_report(&run_id).await.map_err(error)
}

#[tauri::command]
pub async fn mark_for_redownload(
    state: State<'_, DesktopState>,
    run_id: String,
) -> Result<u64, String> {
    state
        .service
        .mark_for_redownload(&run_id)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn next_scheduled_run(
    state: State<'_, DesktopState>,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, String> {
    Ok(state.service.next_scheduled_run().await)
}

#[tauri::command]
pub async fn install_os_schedule(state: State<'_, DesktopState>) -> Result<String, String> {
    state.service.install_os_schedule().await.map_err(error)
}

#[tauri::command]
pub async fn remove_os_schedule(state: State<'_, DesktopState>) -> Result<String, String> {
    state.service.remove_os_schedule().await.map_err(error)
}

#[tauri::command]
pub async fn os_schedule_status(state: State<'_, DesktopState>) -> Result<String, String> {
    state.service.os_schedule_status().await.map_err(error)
}

#[tauri::command]
pub async fn set_smtp_password(
    state: State<'_, DesktopState>,
    password: Option<String>,
) -> Result<(), String> {
    state
        .service
        .set_smtp_password(password)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn set_s3_password(
    state: State<'_, DesktopState>,
    password: Option<String>,
) -> Result<(), String> {
    state.service.set_s3_password(password).await.map_err(error)
}

#[tauri::command]
pub async fn connect_gmail_oauth(
    app: AppHandle,
    state: State<'_, DesktopState>,
    account_id: AccountId,
) -> Result<(), String> {
    let opener = app.clone();
    state
        .service
        .connect_gmail_oauth(account_id, move |url| {
            opener
                .opener()
                .open_url(url, None::<&str>)
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn oauth_client_secret_present(state: State<'_, DesktopState>) -> Result<bool, String> {
    Ok(state.service.oauth_client_secret_present().await)
}

#[tauri::command]
pub async fn oauth_builtin_client_available(
    state: State<'_, DesktopState>,
) -> Result<bool, String> {
    Ok(state.service.oauth_builtin_client_available())
}

#[tauri::command]
pub async fn set_oauth_client_secret(
    state: State<'_, DesktopState>,
    secret: Option<String>,
) -> Result<(), String> {
    state
        .service
        .set_oauth_client_secret(secret)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn import_oauth_client_json(
    state: State<'_, DesktopState>,
    content: String,
) -> Result<Settings, String> {
    state
        .service
        .clone()
        .import_google_oauth_client_json(&content)
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn reset_oauth_client(state: State<'_, DesktopState>) -> Result<Settings, String> {
    state
        .service
        .clone()
        .clear_google_oauth_override()
        .await
        .map_err(error)
}

#[tauri::command]
pub async fn s3_sync(state: State<'_, DesktopState>) -> Result<Option<(u64, u64)>, String> {
    state.service.sync_s3().await.map_err(error)
}

#[tauri::command]
pub async fn archive_folders(
    state: State<'_, DesktopState>,
    account_id: AccountId,
    kind: DataKind,
) -> Result<Vec<ArchiveFolderSummary>, String> {
    state
        .service
        .archive_folders(account_id, kind)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn archive_search(
    state: State<'_, DesktopState>,
    query: ArchiveQuery,
) -> Result<ArchiveSearchPage, String> {
    state
        .service
        .archive_search(query)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn archive_message(
    state: State<'_, DesktopState>,
    account_id: AccountId,
    remote_id: String,
) -> Result<ArchiveMessageDetail, String> {
    state
        .service
        .archive_message(account_id, &remote_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn archive_attachment(
    state: State<'_, DesktopState>,
    account_id: AccountId,
    remote_id: String,
    attachment_index: usize,
) -> Result<String, String> {
    let bytes = state
        .service
        .archive_attachment(account_id, &remote_id, attachment_index)
        .await
        .map_err(|error| error.to_string())?;
    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[tauri::command]
pub async fn archive_export(
    state: State<'_, DesktopState>,
    request: ArchiveExportRequest,
) -> Result<ArchiveExport, String> {
    state
        .service
        .archive_export(request)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn archive_set_legal_hold(
    state: State<'_, DesktopState>,
    account_id: AccountId,
    remote_ids: Vec<String>,
    hold: bool,
) -> Result<u64, String> {
    state
        .service
        .archive_set_legal_hold(account_id, &remote_ids, hold)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn archive_reindex(
    state: State<'_, DesktopState>,
    account_id: AccountId,
) -> Result<u64, String> {
    state
        .service
        .reindex_archive(account_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn list_retention_rules(
    state: State<'_, DesktopState>,
) -> Result<Vec<RetentionRule>, String> {
    state
        .service
        .list_retention_rules()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_retention_rule(
    state: State<'_, DesktopState>,
    rule: RetentionRule,
) -> Result<RetentionRule, String> {
    state
        .service
        .save_retention_rule(rule)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_retention_rule(state: State<'_, DesktopState>, id: i64) -> Result<(), String> {
    state
        .service
        .delete_retention_rule(id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_export_file(
    filename: String,
    content_base64: String,
    filter_name: String,
    extensions: Vec<String>,
    default_path: Option<String>,
) -> Result<Option<String>, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content_base64)
        .map_err(|error| format!("Некорректные данные файла: {error}"))?;
    let name = if filename.trim().is_empty() {
        "mailbackup-export".to_string()
    } else {
        filename
    };
    let mut dialog = rfd::AsyncFileDialog::new().set_file_name(&name);
    if let Some(default_path) = default_path.filter(|value| !value.trim().is_empty()) {
        if let Some(parent) = std::path::Path::new(&default_path).parent() {
            if parent.is_dir() {
                dialog = dialog.set_directory(parent);
            }
        }
    }
    let extension_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
    if !extension_refs.is_empty() {
        dialog = dialog.add_filter(
            if filter_name.trim().is_empty() {
                "Файлы"
            } else {
                &filter_name
            },
            &extension_refs,
        );
    }
    let Some(handle) = dialog.save_file().await else {
        return Ok(None);
    };
    handle
        .write(&bytes)
        .await
        .map_err(|error| format!("Не удалось сохранить файл: {error}"))?;
    Ok(Some(handle.path().display().to_string()))
}

#[tauri::command]
pub async fn open_archive_folder(state: State<'_, DesktopState>) -> Result<String, String> {
    let settings = state.service.settings().await;
    crate::platform::open_folder(&settings.archive_dir)?;
    Ok(settings.archive_dir.display().to_string())
}

#[tauri::command]
pub async fn shutdown(state: State<'_, DesktopState>) -> Result<(), String> {
    state.service.clone().shutdown().await;
    Ok(())
}

#[allow(dead_code)]
fn _assert_service_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AppService>();
}
