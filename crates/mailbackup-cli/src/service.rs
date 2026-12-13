use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use tokio::time::sleep;

use mailbackup_core::RunTrigger;
use mailbackup_runtime::{AppPaths, AppService};

pub const SERVICE_NAME: &str = "MailBackupService";

#[cfg(windows)]
pub fn run(_data_dir: PathBuf) -> anyhow::Result<()> {
    use std::ffi::OsString;
    use windows_service::service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::service_dispatcher;

    windows_service::define_windows_service!(ffi_service_main, service_main);

    fn service_main(arguments: Vec<OsString>) {
        let data_dir = data_dir_from_args(&arguments)
            .or_else(|| {
                let args = std::env::args_os().collect::<Vec<_>>();
                data_dir_from_args(&args)
            })
            .or_else(|| std::env::var_os("MAILBACKUP_DATA_DIR").map(PathBuf::from));
        let Some(data_dir) = data_dir else {
            tracing::error!("mailbackup-service: --data-dir is required");
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let status_handle = match service_control_handler::register(SERVICE_NAME, {
            let stop = stop.clone();
            move |control| match control {
                ServiceControl::Stop | ServiceControl::Shutdown => {
                    stop.store(true, Ordering::SeqCst);
                    ServiceControlHandlerResult::NoError
                }
                ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
                _ => ServiceControlHandlerResult::NotImplemented,
            }
        }) {
            Ok(handle) => handle,
            Err(error) => {
                tracing::error!(%error, "cannot register service control handler");
                return;
            }
        };

        let _ = status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Running,
            controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        });

        let result = run_loop(data_dir, stop);
        if let Err(error) = &result {
            tracing::error!(%error, "service stopped with an error");
        }
        let code = if result.is_ok() { 0 } else { 1 };
        let _ = status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Stopped,
            controls_accepted: ServiceControlAccept::empty(),
            exit_code: ServiceExitCode::Win32(code),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        });
    }

    service_dispatcher::start(SERVICE_NAME, ffi_service_main)
        .map_err(|error| anyhow::anyhow!("service dispatcher: {error}"))
}

#[cfg(not(windows))]
pub fn run(_data_dir: PathBuf) -> anyhow::Result<()> {
    anyhow::bail!("mailbackup-service is only available on Windows")
}

fn data_dir_from_args(arguments: &[std::ffi::OsString]) -> Option<PathBuf> {
    arguments
        .windows(2)
        .find(|pair| pair[0] == "--data-dir")
        .map(|pair| PathBuf::from(&pair[1]))
}

fn run_loop(data_dir: PathBuf, stop: Arc<AtomicBool>) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let paths = AppPaths::for_data_dir(data_dir);
        paths.ensure()?;
        let service = AppService::open(paths.clone()).await?;
        tracing::info!(
            data_dir = %paths.data_dir.display(),
            "MailBackup service started"
        );
        let mut announced_next = None;

        while !stop.load(Ordering::SeqCst) {
            let settings = match service.reload_settings().await {
                Ok(settings) => settings,
                Err(error) => {
                    tracing::error!(%error, "could not reload settings");
                    service.settings().await
                }
            };
            let Some(next) =
                mailbackup_core::schedule::next_occurrence(&settings.schedule, Local::now())
            else {
                tracing::debug!("schedule is disabled; waiting");
                sleep(Duration::from_secs(60)).await;
                continue;
            };
            if announced_next != Some(next) {
                tracing::info!(next = %next, "next scheduled backup");
                announced_next = Some(next);
            }
            let wait = {
                let seconds = (next - Local::now()).num_seconds();
                Duration::from_secs(seconds.max(0) as u64)
            };
            // Re-read the schedule at least every 30 seconds so a change saved
            // in the GUI takes effect without a service restart.
            if !sleep_interruptible(wait.min(Duration::from_secs(30)), &stop).await {
                break;
            }
            if stop.load(Ordering::SeqCst) {
                break;
            }
            // A 30-second wake-up can end a few milliseconds before the due
            // time and the next loop's next_occurrence() would then skip to
            // tomorrow. A small tolerance makes the run happen even if the
            // final check lands just before the exact second.
            if (next - Local::now()).num_seconds() > 1 {
                continue;
            }
            let accounts = service
                .list_accounts()
                .await?
                .into_iter()
                .filter(|view| view.account.enabled)
                .map(|view| view.account.id)
                .collect::<Vec<_>>();
            if accounts.is_empty() {
                tracing::warn!("scheduled backup skipped: no enabled accounts");
                continue;
            }
            let run_id = match service.start_backup(accounts, RunTrigger::Schedule).await {
                Ok(run_id) => run_id,
                Err(error) => {
                    tracing::error!(%error, "scheduled backup could not start");
                    continue;
                }
            };
            tracing::info!(%run_id, "scheduled backup started");
            while !stop.load(Ordering::SeqCst) {
                if let Ok(details) = service.run_details(&run_id).await {
                    if details.run.status.is_finished() {
                        tracing::info!(
                            %run_id,
                            status = ?details.run.status,
                            "scheduled backup finished"
                        );
                        break;
                    }
                }
                sleep(Duration::from_secs(5)).await;
            }
            if stop.load(Ordering::SeqCst) {
                let _ = service.stop_backup(&run_id).await;
                break;
            }
        }
        tracing::info!("MailBackup service stopped");
        Ok::<(), anyhow::Error>(())
    })
}

/// Sleep in one-second slices so a service stop request is handled promptly.
async fn sleep_interruptible(duration: Duration, stop: &Arc<AtomicBool>) -> bool {
    let deadline = tokio::time::Instant::now() + duration;
    loop {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return true;
        }
        let slice = (deadline - now).min(Duration::from_secs(1));
        sleep(slice).await;
    }
}
