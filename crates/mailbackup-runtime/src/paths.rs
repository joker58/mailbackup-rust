use std::path::PathBuf;

use directories::BaseDirs;
use mailbackup_core::{CoreError, Result};

/// Per-user application directories.
///
/// * Windows: `%LOCALAPPDATA%\MailBackup-Rust`
/// * macOS: `~/Library/Application Support/MailBackup-Rust`
/// * Linux: `$XDG_DATA_HOME/MailBackup-Rust` (usually `~/.local/share/...`)
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db_path: PathBuf,
    pub default_archive_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self> {
        let base = BaseDirs::new().ok_or_else(|| {
            CoreError::config("Не удалось определить каталог данных текущего пользователя")
        })?;
        Ok(Self::from_parts(
            base.data_local_dir().join("MailBackup-Rust"),
            base.home_dir().join("MailBackup-Archive"),
        ))
    }

    /// Test/portable mode: everything under one directory.
    pub fn for_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        Self {
            logs_dir: data_dir.join("logs"),
            db_path: data_dir.join("mailbackup.db"),
            default_archive_dir: data_dir.join("archive"),
            data_dir,
        }
    }

    fn from_parts(data_dir: PathBuf, default_archive_dir: PathBuf) -> Self {
        Self {
            logs_dir: data_dir.join("logs"),
            db_path: data_dir.join("mailbackup.db"),
            data_dir,
            default_archive_dir,
        }
    }

    pub fn ensure(&self) -> Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.logs_dir)?;
        std::fs::create_dir_all(&self.default_archive_dir)?;
        Ok(())
    }
}
