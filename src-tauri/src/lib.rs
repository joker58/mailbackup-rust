mod commands;
mod dashboard_export;
mod events;
mod platform;
mod service_control;
mod state;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};

use mailbackup_runtime::{AppPaths, AppService};

use crate::state::DesktopState;

static APP_QUITTING: AtomicBool = AtomicBool::new(false);
static TRAY_READY: AtomicBool = AtomicBool::new(false);

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn start_backup_all(app: &tauri::AppHandle) {
    let service = app.state::<DesktopState>().service.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = service
            .start_backup(Vec::new(), mailbackup_core::RunTrigger::Manual)
            .await
        {
            tracing::warn!(%error, "Фоновый бэкап из трея не запущен");
        }
    });
}

fn open_archive(app: &tauri::AppHandle) {
    let service = app.state::<DesktopState>().service.clone();
    tauri::async_runtime::spawn(async move {
        let settings = service.settings().await;
        if let Err(error) = platform::open_folder(&settings.archive_dir) {
            tracing::warn!(%error, "Не удалось открыть папку архива");
        }
    });
}

fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Открыть MailBackup-Rust", true, None::<&str>)?;
    let backup = MenuItem::with_id(app, "backup-all", "Бэкап всех ящиков", true, None::<&str>)?;
    let archive = MenuItem::with_id(
        app,
        "open-archive",
        "Открыть папку архива",
        true,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &backup, &archive, &separator, &quit])?;

    let mut builder = TrayIconBuilder::with_id("mailbackup-tray")
        .tooltip("MailBackup-Rust")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "backup-all" => start_backup_all(app),
            "open-archive" => open_archive(app),
            "quit" => {
                APP_QUITTING.store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            let open = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if open {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    let tray = builder.build(app)?;
    // TrayIcon is reference-counted and removes itself when dropped; the app
    // owns it for the whole process lifetime.
    std::mem::forget(tray);
    TRAY_READY.store(true, Ordering::SeqCst);
    Ok(())
}

pub fn run() {
    let paths = match AppPaths::discover() {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("MailBackup-Rust: {error}");
            std::process::exit(1);
        }
    };
    let _log_guard = mailbackup_runtime::init_logging(&paths.logs_dir, "info").ok();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data_dir = %paths.data_dir.display(),
        logs_dir = %paths.logs_dir.display(),
        "MailBackup-Rust starting"
    );
    let service = match tauri::async_runtime::block_on(AppService::open(paths)) {
        Ok(service) => service,
        Err(error) => {
            eprintln!("MailBackup-Rust: не удалось открыть приложение: {error}");
            std::process::exit(1);
        }
    };
    let service_for_setup = service.clone();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .manage(DesktopState {
            service: service.clone(),
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if TRAY_READY.load(Ordering::SeqCst) && !APP_QUITTING.load(Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            if let Err(error) = setup_tray(app.handle()) {
                tracing::warn!(%error, "Системный трей недоступен");
            }
            events::spawn(app.handle().clone(), service_for_setup.clone());
            let scheduler = service_for_setup.clone();
            tauri::async_runtime::spawn(async move {
                scheduler.start_scheduler().await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_accounts,
            commands::get_account,
            commands::save_account,
            commands::delete_account,
            commands::set_secret,
            commands::test_connection,
            commands::import_accounts,
            commands::export_template,
            commands::export_restore_template,
            commands::get_settings,
            commands::save_settings,
            commands::app_lock_status,
            commands::configure_app_lock,
            commands::verify_app_lock,
            commands::get_disk_space,
            commands::export_dashboard_xlsx,
            service_control::service_status,
            service_control::is_elevated,
            service_control::restart_elevated,
            service_control::service_install,
            service_control::service_control,
            service_control::service_uninstall,
            commands::start_backup,
            commands::stop_backup,
            commands::active_runs,
            commands::list_runs,
            commands::run_details,
            commands::list_snapshots,
            commands::start_restore,
            commands::start_restore_batch,
            commands::stop_restore,
            commands::list_restore_jobs,
            commands::get_restore_job,
            commands::start_verify,
            commands::list_verify_runs,
            commands::get_verify_report,
            commands::mark_for_redownload,
            commands::next_scheduled_run,
            commands::install_os_schedule,
            commands::remove_os_schedule,
            commands::os_schedule_status,
            commands::set_smtp_password,
            commands::set_s3_password,
            commands::s3_sync,
            commands::archive_folders,
            commands::archive_search,
            commands::archive_message,
            commands::archive_attachment,
            commands::archive_export,
            commands::archive_set_legal_hold,
            commands::archive_reindex,
            commands::list_retention_rules,
            commands::save_retention_rule,
            commands::delete_retention_rule,
            commands::save_export_file,
            commands::open_archive_folder,
            commands::open_logs_folder,
            commands::shutdown,
        ]);

    if let Err(error) = builder.run(tauri::generate_context!()) {
        eprintln!("MailBackup-Rust: {error}");
        std::process::exit(1);
    }
}
