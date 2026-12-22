use std::collections::HashSet;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use mailbackup_core::{
    Account, ArchiveEntry, BackupSink, ByteStream, CoreError, DataKind, EntryMeta, ExistingItem,
    GmailDedupeIndex, Provider, PutOutcome, Result, SnapshotManifest,
};

use crate::atomic;
use crate::checksum::write_kind_checksums;
use crate::db::{ts, Database};
use crate::items::NewItem;

/// `<archive_root>/<account-dir>`.
pub fn account_root(archive_root: &Path, account: &Account) -> PathBuf {
    archive_root.join(account.account_dir())
}

fn is_kind_path(relative: &str, kind: DataKind) -> bool {
    let expected = kind.archive_dir();
    relative == expected || relative.starts_with(&format!("{expected}/"))
}

fn short_hash(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    hex::encode(&digest[..4])
}

fn add_suffix(path: &str, suffix: &str) -> String {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let new_name = if ext.is_empty() {
        format!("{stem}__{suffix}")
    } else {
        format!("{stem}__{suffix}.{ext}")
    };
    if dir.is_empty() {
        new_name
    } else {
        format!("{dir}/{new_name}")
    }
}

/// Writes one data kind of one account into the open archive.
pub struct ArchiveSink {
    db: Database,
    account: Account,
    kind: DataKind,
    root: PathBuf,
    account_dir: PathBuf,
    keep_versions: u32,
    compress: bool,
    encryption_key: Option<crate::codec::ArchiveKey>,
}

impl ArchiveSink {
    pub fn new(
        db: Database,
        archive_root: PathBuf,
        account: Account,
        kind: DataKind,
        keep_versions: u32,
    ) -> Self {
        let account_dir = account_root(&archive_root, &account);
        Self {
            db,
            account,
            kind,
            root: archive_root,
            account_dir,
            keep_versions,
            compress: false,
            encryption_key: None,
        }
    }

    pub fn with_compression(mut self, compress: bool) -> Self {
        self.compress = compress;
        self
    }

    pub fn with_encryption(mut self, key: Option<crate::codec::ArchiveKey>) -> Self {
        self.encryption_key = key;
        self
    }

    pub fn account_dir(&self) -> &Path {
        &self.account_dir
    }

    /// Gmail exposes the same message in INBOX, All Mail, Important, Starred
    /// and labels under different UIDs. Older archive versions stored each
    /// copy as a separate item. Collapse those rows/files once before a sync;
    /// the operation is idempotent and fast when there are no duplicates.
    async fn cleanup_gmail_duplicates(&self) -> Result<()> {
        let report = self.db.cleanup_gmail_duplicates(self.account.id).await?;
        if report.removed_rows == 0 {
            return Ok(());
        }
        // Historical snapshots are self-contained manifests referencing old
        // duplicate paths. Preserve files they still need rather than breaking
        // an older restore; the live index and checksums only reference the
        // canonical copy. If a manifest cannot be read, be conservative and
        // preserve every removed path.
        let mut snapshot_paths: HashSet<String> = HashSet::new();
        let mut manifests_ok = true;
        for manifest_relative in self.db.snapshot_manifest_paths(self.account.id).await? {
            let manifest_path = self.root.join(&manifest_relative);
            match tokio::fs::read(&manifest_path).await {
                Ok(bytes) => match serde_json::from_slice::<SnapshotManifest>(&bytes) {
                    Ok(manifest) => {
                        snapshot_paths
                            .extend(manifest.items.into_iter().map(|item| item.relative_path));
                    }
                    Err(error) => {
                        tracing::warn!(
                            account = %self.account.email,
                            path = %manifest_path.display(),
                            error = %error,
                            "Gmail duplicate cleanup: cannot parse snapshot manifest; preserving removed files"
                        );
                        manifests_ok = false;
                    }
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::warn!(
                        account = %self.account.email,
                        path = %manifest_path.display(),
                        error = %error,
                        "Gmail duplicate cleanup: cannot read snapshot manifest; preserving removed files"
                    );
                    manifests_ok = false;
                }
            }
        }
        let mut removed_files = 0_usize;
        let mut preserved_snapshot_files = 0_usize;
        for relative in &report.removed_paths {
            if !manifests_ok || snapshot_paths.contains(relative) {
                preserved_snapshot_files += 1;
                continue;
            }
            let absolute = match self.absolute(relative) {
                Ok(path) => path,
                Err(error) => {
                    tracing::warn!(
                        account = %self.account.email,
                        path = %relative,
                        error = %error,
                        "Gmail duplicate cleanup: cannot resolve archive path"
                    );
                    continue;
                }
            };
            match tokio::fs::remove_file(&absolute).await {
                Ok(()) => removed_files += 1,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::warn!(
                        account = %self.account.email,
                        path = %absolute.display(),
                        error = %error,
                        "Gmail duplicate cleanup: cannot remove duplicate archive file"
                    );
                }
            }
        }
        // Keep the portable checksum list in sync immediately; a crash before
        // the next finish must not leave entries for removed duplicate rows.
        write_kind_checksums(&self.db, &self.root, &self.account, self.kind).await?;
        tracing::info!(
            account = %self.account.email,
            removed_rows = report.removed_rows,
            removed_files,
            preserved_snapshot_files,
            canonical_updated = report.canonical_updated,
            "Gmail duplicate archive copies collapsed; folder membership preserved in metadata"
        );
        Ok(())
    }

    fn absolute(&self, relative: &str) -> Result<PathBuf> {
        atomic::safe_join(&self.account_dir, relative)
    }

    async fn unique_relative(&self, remote_id: &str, requested: &str) -> Result<String> {
        let mut candidate = requested.to_string();
        for attempt in 0..16_u32 {
            match self
                .db
                .item_by_path(self.account.id, self.kind, &candidate)
                .await?
            {
                Some(item) if item.remote_id != remote_id => {
                    let suffix = if attempt == 0 {
                        short_hash(remote_id)
                    } else {
                        format!("{}-{attempt}", short_hash(remote_id))
                    };
                    candidate = add_suffix(requested, &suffix);
                }
                _ => return Ok(candidate),
            }
        }
        Err(CoreError::storage(format!(
            "Не удалось подобрать уникальный путь для {requested}"
        )))
    }

    fn version_relative(&self, relative: &str, sha256: &str) -> String {
        let prefix = format!("{}/", DataKind::Files.archive_dir());
        let sub = relative.strip_prefix(&prefix).unwrap_or(relative);
        format!("files/.versions/{sha256}/{sub}")
    }

    fn object_path(&self, sha256: &str) -> PathBuf {
        let prefix = sha256.get(..2).unwrap_or("00");
        self.account_dir
            .join("_meta")
            .join("objects")
            .join(prefix)
            .join(sha256)
    }

    /// Content-addressed deduplication that keeps the archive readable: the
    /// canonical object is hard-linked into the normal path when the filesystem
    /// supports links, otherwise it is copied. One physical copy is retained
    /// for all identical messages/files in this account.
    async fn deduplicate(&self, destination: &Path, sha256: &str) -> Result<()> {
        let object = self.object_path(sha256);
        atomic::ensure_parent(&object).await?;
        if !tokio::fs::try_exists(&object).await.unwrap_or(false) {
            if tokio::fs::rename(destination, &object).await.is_err() {
                tokio::fs::copy(destination, &object).await?;
            }
        }
        if tokio::fs::try_exists(destination).await.unwrap_or(false) {
            tokio::fs::remove_file(destination).await.ok();
        }
        if tokio::fs::hard_link(&object, destination).await.is_err() {
            tokio::fs::copy(&object, destination).await?;
        }
        Ok(())
    }

    async fn move_to_version(&self, relative: &str, sha256: &str) -> Result<String> {
        let version_rel = self.version_relative(relative, sha256);
        let source = self.absolute(relative)?;
        let destination = self.absolute(&version_rel)?;
        atomic::ensure_parent(&destination).await?;
        if tokio::fs::try_exists(&destination).await.unwrap_or(false) {
            // The same content is already preserved under this checksum.
            tokio::fs::remove_file(&source).await.ok();
            return Ok(version_rel);
        }
        match tokio::fs::rename(&source, &destination).await {
            Ok(()) => {}
            Err(_) => {
                tokio::fs::copy(&source, &destination).await?;
                tokio::fs::remove_file(&source).await.ok();
            }
        }
        Ok(version_rel)
    }

    async fn append_journal(&self, items: i64, checksums: &Path) -> Result<()> {
        let meta_dir = self.account_dir.join("_meta");
        tokio::fs::create_dir_all(&meta_dir).await?;
        let line = serde_json::json!({
            "ts": ts(chrono::Utc::now()),
            "event": "sync_finished",
            "kind": self.kind.as_str(),
            "items": items,
            "checksums": checksums.file_name().map(|name| name.to_string_lossy().to_string()),
        });
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(meta_dir.join("state.jsonl"))
            .await?;
        file.write_all(format!("{line}\n").as_bytes()).await?;
        file.flush().await?;
        Ok(())
    }
}

#[async_trait]
impl BackupSink for ArchiveSink {
    async fn begin(&self) -> Result<()> {
        tokio::fs::create_dir_all(self.account_dir.join(self.kind.archive_dir())).await?;
        tokio::fs::create_dir_all(self.account_dir.join("_meta")).await?;
        if self.kind == DataKind::Mail && self.account.provider == Provider::Gmail {
            self.cleanup_gmail_duplicates().await?;
        }
        Ok(())
    }

    async fn put(&self, entry: ArchiveEntry, mut data: ByteStream) -> Result<PutOutcome> {
        if !is_kind_path(&entry.relative_path, self.kind) {
            return Err(CoreError::invalid(format!(
                "Путь {} не относится к разделу {}",
                entry.relative_path,
                self.kind.archive_dir()
            )));
        }
        let requested = crate::codec::stored_path(
            &entry.relative_path,
            self.compress,
            self.encryption_key.is_some(),
        );
        let relative = self.unique_relative(&entry.remote_id, &requested).await?;
        let destination = self.absolute(&relative)?;
        atomic::ensure_parent(&destination).await?;

        let temp = destination.with_file_name(format!(".mb-tmp-{}", Uuid::new_v4()));
        let mut file = tokio::fs::File::create(&temp).await?;
        let mut buffer = vec![0_u8; 128 * 1024];
        let write_result: Result<()> = async {
            loop {
                let read = data.read(&mut buffer).await?;
                if read == 0 {
                    break;
                }
                file.write_all(&buffer[..read]).await?;
            }
            file.flush().await?;
            file.sync_all().await?;
            Ok(())
        }
        .await;
        drop(file);
        if let Err(error) = write_result {
            tokio::fs::remove_file(&temp).await.ok();
            return Err(error);
        }
        let mut stored_temp = temp;
        if self.compress {
            let compressed = destination.with_file_name(format!(".mb-gz-{}", Uuid::new_v4()));
            crate::codec::gzip_file(&stored_temp, &compressed).await?;
            tokio::fs::remove_file(&stored_temp).await.ok();
            stored_temp = compressed;
        }
        if let Some(key) = self.encryption_key {
            let encrypted = destination.with_file_name(format!(".mb-enc-{}", Uuid::new_v4()));
            crate::codec::encrypt_file(&stored_temp, &encrypted, key).await?;
            tokio::fs::remove_file(&stored_temp).await.ok();
            stored_temp = encrypted;
        }
        let (sha256, stored_size) = crate::checksum::sha256_file(&stored_temp).await?;
        let mut search = entry.search.clone();
        if search.subject.is_none() {
            search.subject = entry.relative_path.rsplit('/').next().map(str::to_string);
        }
        if search.body.is_none() && self.kind != DataKind::Mail {
            search.body = Some(entry.scope.clone());
        }

        let existing = self
            .db
            .item_by_remote(self.account.id, self.kind, &entry.remote_id)
            .await?;
        let destination_exists = tokio::fs::try_exists(&destination).await.unwrap_or(false);

        if let Some(old) = &existing {
            if old.sha256 == sha256
                && destination_exists
                && old.relative_path == relative
                && old.status != mailbackup_core::ItemStatus::Corrupt
            {
                tokio::fs::remove_file(&stored_temp).await.ok();
                let upsert = self
                    .db
                    .upsert_item(
                        self.account.id,
                        self.kind,
                        &NewItem {
                            remote_id: entry.remote_id,
                            scope: entry.scope,
                            relative_path: relative,
                            sha256,
                            size_bytes: stored_size as i64,
                            revision: entry.revision,
                            meta: entry.meta,
                        },
                    )
                    .await?;
                self.db
                    .upsert_search(self.account.id, self.kind, upsert.id, &search)
                    .await?;
                return Ok(PutOutcome::Unchanged);
            }
        }

        // Preserve the previous version of a changed Disk file. Mail and DAV
        // items are immutable by UID/href, so a change there is a repair.
        let mut version: Option<(String, String, i64)> = None;
        if destination_exists && self.kind == DataKind::Files && self.keep_versions > 0 {
            let old_sha = match &existing {
                Some(item) => Some((item.sha256.clone(), item.size_bytes)),
                None => crate::checksum::sha256_file(&destination)
                    .await
                    .ok()
                    .map(|(hash, size)| (hash, size as i64)),
            };
            if let Some((old_sha, old_size)) = old_sha {
                if old_sha != sha256 {
                    let version_rel = self.move_to_version(&relative, &old_sha).await?;
                    version = Some((old_sha, version_rel, old_size));
                }
            }
        }

        let old_path = existing.as_ref().map(|item| item.relative_path.clone());
        let upsert = self
            .db
            .upsert_item(
                self.account.id,
                self.kind,
                &NewItem {
                    remote_id: entry.remote_id.clone(),
                    scope: entry.scope.clone(),
                    relative_path: relative.clone(),
                    sha256: sha256.clone(),
                    size_bytes: stored_size as i64,
                    revision: entry.revision.clone(),
                    meta: entry.meta.clone(),
                },
            )
            .await?;
        self.db
            .upsert_search(self.account.id, self.kind, upsert.id, &search)
            .await?;

        if let Some((version_sha, version_path, version_size)) = version {
            self.db
                .insert_version(upsert.id, &version_sha, &version_path, version_size)
                .await?;
            if self.keep_versions > 0 {
                let expired = self
                    .db
                    .expired_versions(upsert.id, self.keep_versions as usize)
                    .await?;
                for path in &expired {
                    if let Ok(absolute) = self.absolute(path) {
                        tokio::fs::remove_file(absolute).await.ok();
                    }
                }
                self.db.delete_versions(upsert.id, &expired).await?;
            }
        }

        atomic::replace_with_temp(&stored_temp, &destination).await?;
        if self.encryption_key.is_none() {
            if let Err(error) = self.deduplicate(&destination, &sha256).await {
                tracing::warn!(
                    path = %relative,
                    %error,
                    "archive: deduplication failed, keeping the regular file"
                );
            }
        }
        tracing::debug!(
            account = %self.account.email,
            kind = self.kind.as_str(),
            remote_id = %entry.remote_id,
            path = %relative,
            bytes = stored_size,
            "archive item written"
        );

        if let Some(old_path) = old_path {
            if old_path != relative {
                if let Ok(old_absolute) = self.absolute(&old_path) {
                    tokio::fs::remove_file(old_absolute).await.ok();
                }
                self.db
                    .delete_checksum(self.account.id, self.kind, &old_path)
                    .await?;
            }
        }

        Ok(PutOutcome::Written)
    }

    async fn update_meta(&self, remote_id: &str, meta: &EntryMeta) -> Result<()> {
        self.db
            .update_meta(self.account.id, self.kind, remote_id, meta)
            .await
    }

    async fn update_flags(&self, remote_id: &str, flags: &[String]) -> Result<()> {
        if let Some(mut item) = self
            .db
            .item_by_remote(self.account.id, self.kind, remote_id)
            .await?
        {
            item.meta.flags = flags.to_vec();
            self.db
                .update_meta(self.account.id, self.kind, remote_id, &item.meta)
                .await?;
        }
        Ok(())
    }

    async fn update_flags_batch(&self, updates: &[(String, Vec<String>)]) -> Result<()> {
        self.db
            .update_flags_batch(self.account.id, self.kind, updates)
            .await
            .map(|_| ())
    }

    async fn gmail_dedupe_index(&self) -> Result<GmailDedupeIndex> {
        self.db.gmail_dedupe_index(self.account.id).await
    }

    async fn set_gmail_msgids(&self, updates: &[(String, u64)]) -> Result<()> {
        self.db
            .set_gmail_msgids_batch(self.account.id, self.kind, updates)
            .await
            .map(|_| ())
    }

    async fn add_mail_folders(&self, updates: &[(String, String, Option<u64>)]) -> Result<()> {
        self.db
            .add_mail_folders_batch(self.account.id, self.kind, updates)
            .await
            .map(|_| ())
    }

    async fn mark_missing(&self, seen_remote_ids: &HashSet<String>) -> Result<u64> {
        self.db
            .mark_missing(self.account.id, self.kind, seen_remote_ids)
            .await
    }

    async fn existing(&self) -> Result<Vec<ExistingItem>> {
        let items = self
            .db
            .list_items(self.account.id, Some(self.kind), false)
            .await?;
        Ok(items
            .into_iter()
            .map(|item| ExistingItem {
                remote_id: item.remote_id,
                revision: item.revision,
                sha256: item.sha256,
                relative_path: item.relative_path,
                status: item.status,
            })
            .collect())
    }

    async fn finish(&self) -> Result<()> {
        let path = write_kind_checksums(&self.db, &self.root, &self.account, self.kind).await?;
        let count = self
            .db
            .count_items(self.account.id)
            .await
            .unwrap_or_default();
        self.append_journal(count, &path).await?;
        tracing::info!(
            account = %self.account.email,
            kind = self.kind.as_str(),
            items = count,
            checksums = %path.display(),
            "archive kind finished"
        );
        Ok(())
    }
}
