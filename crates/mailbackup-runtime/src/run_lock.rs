use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Cross-process guard for backups that share a data directory.
///
/// The lock is an OS-level exclusive lock on `.backup.lock` (flock on Unix,
/// LockFileEx on Windows). The operating system releases it automatically if
/// the owning GUI or service process exits, crashes or is killed, so a dead
/// process no longer blocks the next backup for six hours. The file itself is
/// kept in place; it only carries diagnostic `pid=...` text and is never used
/// as the source of truth for whether the lock is held.
static SAME_PROCESS_LOCKS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub struct RunLock {
    file: Option<File>,
    path: PathBuf,
}

impl RunLock {
    pub fn acquire(data_dir: &Path) -> io::Result<Option<Self>> {
        {
            let mut guard = SAME_PROCESS_LOCKS
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let path = data_dir.join(".backup.lock");
            if guard.iter().any(|candidate| candidate == &path) {
                return Ok(None);
            }
            guard.push(path);
        }

        let path = data_dir.join(".backup.lock");
        let result = (|| -> io::Result<Option<Self>> {
            let mut file = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(&path)?;
            if !try_lock_exclusive(&file)? {
                return Ok(None);
            }
            // We own the lock now. Contents are diagnostic only; the lock is
            // held by the open file handle until this guard is dropped.
            let _ = file.set_len(0);
            let _ = file.seek(SeekFrom::Start(0));
            let _ = writeln!(file, "pid={}", std::process::id());
            let _ = file.flush();
            Ok(Some(Self {
                file: Some(file),
                path: path.clone(),
            }))
        })();

        if !matches!(result, Ok(Some(_))) {
            remove_process_lock(&path);
        }
        result
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        if let Some(file) = self.file.take() {
            let _ = unlock_file(&file);
            drop(file);
        }
        remove_process_lock(&self.path);
    }
}

fn remove_process_lock(path: &Path) {
    let mut guard = SAME_PROCESS_LOCKS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(position) = guard.iter().position(|candidate| candidate == path) {
        guard.swap_remove(position);
    }
}

#[cfg(unix)]
fn try_lock_exclusive(file: &File) -> io::Result<bool> {
    use std::os::unix::io::AsRawFd;

    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::EWOULDBLOCK) || error.raw_os_error() == Some(libc::EAGAIN)
    {
        Ok(false)
    } else {
        Err(error)
    }
}

#[cfg(unix)]
fn unlock_file(file: &File) -> io::Result<()> {
    use std::os::unix::io::AsRawFd;

    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn try_lock_exclusive(file: &File) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        LockFileEx, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let result = unsafe {
        LockFileEx(
            file.as_raw_handle() as HANDLE,
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &mut overlapped,
        )
    };
    if result != 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    // ERROR_SHARING_VIOLATION (32) / ERROR_LOCK_VIOLATION (33): another owner.
    if matches!(error.raw_os_error(), Some(32) | Some(33)) {
        Ok(false)
    } else {
        Err(error)
    }
}

#[cfg(windows)]
fn unlock_file(file: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::UnlockFileEx;
    use windows_sys::Win32::System::IO::OVERLAPPED;

    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let result = unsafe { UnlockFileEx(file.as_raw_handle() as HANDLE, 0, 1, 0, &mut overlapped) };
    if result != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(unix, windows)))]
fn try_lock_exclusive(_file: &File) -> io::Result<bool> {
    Ok(true)
}

#[cfg(not(any(unix, windows)))]
fn unlock_file(_file: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::{Mutex, MutexGuard};

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn test_guard() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn lock_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mailbackup-lock-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let _guard = test_guard();
        let dir = lock_dir();
        let first = RunLock::acquire(&dir).unwrap();
        assert!(first.is_some());
        assert!(RunLock::acquire(&dir).unwrap().is_none());
        drop(first);
        assert!(RunLock::acquire(&dir).unwrap().is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn leftover_file_from_dead_process_does_not_block() {
        let _guard = test_guard();
        let dir = lock_dir();
        fs::write(dir.join(".backup.lock"), "pid=99999999\n").unwrap();
        let lock = RunLock::acquire(&dir).unwrap();
        assert!(lock.is_some());
        drop(lock);
        let _ = fs::remove_dir_all(&dir);
    }
}
