use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use mailbackup_core::{Account, CoreError, DataKind, Result};

use crate::db::Database;

pub async fn sha256_file(path: &Path) -> Result<(String, u64)> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 128 * 1024];
    let mut size = 0_u64;
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((hex::encode(hasher.finalize()), size))
}

pub fn format_line(sha256: &str, relative_path: &str) -> String {
    format!("{sha256}  {relative_path}")
}

pub struct ChecksumEntry {
    pub sha256: String,
    pub relative_path: String,
}

pub fn parse_checksums(content: &str) -> Vec<ChecksumEntry> {
    content
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (sha, path) = line.split_once("  ")?;
            if sha.len() != 64 || !sha.chars().all(|ch| ch.is_ascii_hexdigit()) {
                return None;
            }
            Some(ChecksumEntry {
                sha256: sha.to_ascii_lowercase(),
                relative_path: path.trim_start_matches('*').to_string(),
            })
        })
        .collect()
}

/// Writes GNU `sha256sum`-compatible checksum files:
///
/// * `<account>/checksums.sha256` — all data kinds;
/// * `<account>/_meta/checksums-<kind>.sha256` — one file per kind, written by
///   the corresponding sink without racing other kinds.
pub async fn write_account_checksums(
    db: &Database,
    archive_root: &Path,
    account: &Account,
) -> Result<PathBuf> {
    let items = db.list_present_items(account.id).await?;
    let mut lines: Vec<String> = items
        .iter()
        .map(|item| format_line(&item.sha256, &item.relative_path))
        .collect();
    lines.sort();
    let content = lines.join("\n") + "\n";
    let account_dir = archive_root.join(account.account_dir());
    tokio::fs::create_dir_all(account_dir.join("_meta")).await?;
    let path = account_dir.join("checksums.sha256");
    crate::atomic::atomic_write(&path, content.as_bytes()).await?;
    let meta_path = account_dir.join("_meta").join("checksums.sha256");
    crate::atomic::atomic_write(&meta_path, content.as_bytes()).await?;
    Ok(path)
}

pub async fn write_kind_checksums(
    db: &Database,
    archive_root: &Path,
    account: &Account,
    kind: DataKind,
) -> Result<PathBuf> {
    let items = db.list_items(account.id, Some(kind), false).await?;
    let mut lines: Vec<String> = items
        .iter()
        .filter(|item| item.status != mailbackup_core::ItemStatus::DeletedRemote)
        .map(|item| format_line(&item.sha256, &item.relative_path))
        .collect();
    lines.sort();
    let content = lines.join("\n") + "\n";
    let account_dir = archive_root.join(account.account_dir());
    let meta_dir = account_dir.join("_meta");
    tokio::fs::create_dir_all(&meta_dir).await?;
    let path = meta_dir.join(format!("checksums-{}.sha256", kind.as_str()));
    crate::atomic::atomic_write(&path, content.as_bytes()).await?;
    Ok(path)
}

/// Recomputes a file hash and compares it with the stored value.
pub async fn verify_file(path: &Path, expected_sha256: &str) -> Result<VerifyFile> {
    match tokio::fs::metadata(path).await {
        Ok(metadata) => {
            if !metadata.is_file() {
                return Ok(VerifyFile::Missing);
            }
            let (actual, _) = sha256_file(path).await?;
            if actual.eq_ignore_ascii_case(expected_sha256) {
                Ok(VerifyFile::Ok)
            } else {
                Ok(VerifyFile::Corrupt(actual))
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(VerifyFile::Missing),
        Err(error) => Err(CoreError::Io(error)),
    }
}

#[derive(Debug, Clone)]
pub enum VerifyFile {
    Ok,
    Corrupt(String),
    Missing,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gnu_checksum_lines() {
        let content = "# comment\n\
            aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  mail/INBOX/1.eml\n\
            invalid\n";
        let entries = parse_checksums(content);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].relative_path, "mail/INBOX/1.eml");
    }

    #[tokio::test]
    async fn hashes_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        tokio::fs::write(&path, b"abc").await.expect("write");
        let (hash, size) = sha256_file(&path).await.expect("hash");
        assert_eq!(size, 3);
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
