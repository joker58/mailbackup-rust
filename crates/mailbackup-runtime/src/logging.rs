use std::path::{Path, PathBuf};

use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::prelude::*;

use mailbackup_core::{CoreError, Result};

/// Initialises rolling daily file logs plus stderr and returns the guard that
/// must stay alive for the process lifetime.
pub fn init_logging(
    logs_dir: &Path,
    level: &str,
) -> Result<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(logs_dir)?;
    let file_appender = tracing_appender::rolling::daily(logs_dir, "mailbackup.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(level));
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(non_blocking.and(std::io::stderr))
            .with_filter(filter),
    );
    subscriber.try_init().map_err(|error| {
        CoreError::internal(format!("Не удалось инициализировать логирование: {error}"))
    })?;
    Ok(guard)
}

/// Returns the most recent log file for the "open logs" UI action.
pub fn latest_log(logs_dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(logs_dir)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "log"))
        .collect();
    files.sort();
    files.pop()
}
