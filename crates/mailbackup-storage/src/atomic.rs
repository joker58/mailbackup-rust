use std::path::{Component, Path, PathBuf};

use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use mailbackup_core::{CoreError, Result};

/// Joins a remote relative path to a trusted base directory and rejects any
/// traversal or absolute component. This is the last line of defence before a
/// filesystem write.
pub fn safe_join(base: &Path, relative: &str) -> Result<PathBuf> {
    let candidate = Path::new(relative);
    if candidate.is_absolute() {
        return Err(CoreError::invalid(format!(
            "Абсолютный путь запрещён: {relative}"
        )));
    }
    let mut out = base.to_path_buf();
    for component in candidate.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => {
                return Err(CoreError::invalid(format!(
                    "Недопустимый путь в архиве: {relative}"
                )))
            }
        }
    }
    if !out.starts_with(base) {
        return Err(CoreError::invalid(format!(
            "Путь выходит за пределы архива: {relative}"
        )));
    }
    Ok(out)
}

pub async fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    Ok(())
}

fn temp_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let temp_name = format!(".mb-tmp-{}-{}", Uuid::new_v4(), file_name);
    path.with_file_name(temp_name)
}

/// Atomic replace: write to a sibling temp file, fsync, then rename. On
/// Windows an existing destination is removed first because `rename` does not
/// replace files there; the tiny window is covered by the fact that the temp
/// file is complete and can be re-fetched on the next run.
pub async fn replace_with_temp(temp: &Path, destination: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        if tokio::fs::try_exists(destination).await.unwrap_or(false) {
            tokio::fs::remove_file(destination).await?;
        }
    }
    tokio::fs::rename(temp, destination).await?;
    Ok(())
}

pub async fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    ensure_parent(path).await?;
    let temp = temp_path(path);
    let mut file = tokio::fs::File::create(&temp).await?;
    file.write_all(data).await?;
    file.flush().await?;
    file.sync_all().await?;
    drop(file);
    replace_with_temp(&temp, path).await?;
    Ok(())
}

pub async fn atomic_write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    let data = serde_json::to_vec_pretty(value)?;
    atomic_write(path, &data).await
}

/// Filesystem-safe read that never leaves the archive account directory.
pub async fn read_relative(base: &Path, relative: &str) -> Result<Vec<u8>> {
    let path = safe_join(base, relative)?;
    tokio::fs::read(&path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            CoreError::NotFound(format!("Файл архива {}", path.display()))
        } else {
            error.into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        let base = Path::new("/archive/account");
        assert!(safe_join(base, "../secret").is_err());
        assert!(safe_join(base, "/etc/passwd").is_err());
        assert!(safe_join(base, "mail/INBOX/1.eml").is_ok());
    }

    #[tokio::test]
    async fn atomic_write_replaces_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested/data.json");
        atomic_write(&path, b"one").await.expect("write 1");
        atomic_write(&path, b"two").await.expect("write 2");
        assert_eq!(tokio::fs::read(&path).await.expect("read"), b"two");
        assert!(!dir
            .path()
            .join("nested")
            .read_dir()
            .expect("read dir")
            .any(|entry| entry
                .map(|entry| entry.file_name().to_string_lossy().starts_with(".mb-tmp-"))
                .unwrap_or(false)));
    }
}
