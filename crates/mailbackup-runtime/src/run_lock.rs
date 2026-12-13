use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Cross-process guard for backups that share a data directory.
///
/// `create_new` is atomic, so the GUI and the Windows service cannot both
/// start a run against the same SQLite database. A crashed process can leave a
/// stale file behind; it is removed after this age.
const STALE_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

pub struct RunLock {
    path: PathBuf,
}

impl RunLock {
    pub fn acquire(data_dir: &Path) -> io::Result<Option<Self>> {
        let path = data_dir.join(".backup.lock");
        if let Ok(metadata) = fs::metadata(&path) {
            let stale = metadata
                .modified()
                .ok()
                .and_then(|modified| SystemTime::now().duration_since(modified).ok())
                .map(|age| age > STALE_AFTER)
                .unwrap_or(false);
            if stale {
                let _ = fs::remove_file(&path);
            }
        }
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(None),
            Err(error) => return Err(error),
        };
        let _ = writeln!(file, "pid={}", std::process::id());
        Ok(Some(Self { path }))
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let dir = std::env::temp_dir().join(format!("mailbackup-lock-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let first = RunLock::acquire(&dir).unwrap();
        assert!(first.is_some());
        assert!(RunLock::acquire(&dir).unwrap().is_none());
        drop(first);
        assert!(RunLock::acquire(&dir).unwrap().is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
