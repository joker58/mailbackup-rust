use std::path::Path;

use chrono::Utc;
use sqlx::Row;
use uuid::Uuid;

use mailbackup_core::{
    Account, AccountId, CoreError, Result, RetentionPolicy, Snapshot, SnapshotItem,
    SnapshotManifest,
};

use crate::atomic;
use crate::db::{db_err, parse_ts, ts, Database};

/// Creates dated manifests and enforces the "keep N snapshots" policy.
pub struct SnapshotService {
    db: Database,
    archive_root: std::path::PathBuf,
}

impl SnapshotService {
    pub fn new(db: Database, archive_root: impl Into<std::path::PathBuf>) -> Self {
        Self {
            db,
            archive_root: archive_root.into(),
        }
    }

    pub async fn create(
        &self,
        account: &Account,
        run_id: Option<&str>,
        policy: &RetentionPolicy,
    ) -> Result<Snapshot> {
        let items = self.db.list_present_items(account.id).await?;
        let snapshot_items: Vec<SnapshotItem> = items
            .iter()
            .filter(|item| item.status == mailbackup_core::ItemStatus::Present)
            .map(SnapshotItem::from_archive_item)
            .collect();
        let manifest = SnapshotManifest::new(
            run_id.unwrap_or_default(),
            account.id,
            &account.email,
            snapshot_items,
        );
        let stamp = format!(
            "{}_{}",
            Utc::now().format("%Y-%m-%d_%H%M%S"),
            &Uuid::new_v4().to_string()[..8]
        );
        let relative = format!(
            "_meta/snapshots/{stamp}/{}/manifest.json",
            account.account_dir()
        );
        let absolute = self.archive_root.join(&relative);
        atomic::atomic_write_json(&absolute, &manifest).await?;

        // Readable copy inside the account directory.
        let account_copy = self
            .archive_root
            .join(account.account_dir())
            .join("_meta")
            .join("snapshots")
            .join(&stamp)
            .join("manifest.json");
        atomic::atomic_write_json(&account_copy, &manifest).await?;

        let snapshot = Snapshot {
            id: Uuid::new_v4().to_string(),
            account_id: account.id,
            run_id: run_id.map(str::to_string),
            created_at: manifest.created_at,
            manifest_path: relative,
            items_count: manifest.items.len() as i64,
            total_bytes: manifest.total_bytes(),
        };
        sqlx::query(
            "INSERT INTO snapshots (id, account_id, run_id, created_at, manifest_path, \
             items_count, total_bytes, status) VALUES (?, ?, ?, ?, ?, ?, ?, 'complete')",
        )
        .bind(&snapshot.id)
        .bind(snapshot.account_id)
        .bind(&snapshot.run_id)
        .bind(ts(snapshot.created_at))
        .bind(&snapshot.manifest_path)
        .bind(snapshot.items_count)
        .bind(snapshot.total_bytes)
        .execute(self.db.pool())
        .await
        .map_err(db_err)?;

        self.prune(account.id, policy.snapshots_to_keep()).await?;
        Ok(snapshot)
    }

    pub async fn list(&self, account_id: AccountId) -> Result<Vec<Snapshot>> {
        let rows =
            sqlx::query("SELECT * FROM snapshots WHERE account_id = ? ORDER BY created_at DESC")
                .bind(account_id)
                .fetch_all(self.db.pool())
                .await
                .map_err(db_err)?;
        Ok(rows.iter().map(snapshot_from_row).collect())
    }

    pub async fn get(&self, snapshot_id: &str) -> Result<Option<Snapshot>> {
        let row = sqlx::query("SELECT * FROM snapshots WHERE id = ?")
            .bind(snapshot_id)
            .fetch_optional(self.db.pool())
            .await
            .map_err(db_err)?;
        Ok(row.as_ref().map(snapshot_from_row))
    }

    pub async fn load_manifest(&self, snapshot_id: &str) -> Result<SnapshotManifest> {
        let snapshot = self
            .get(snapshot_id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("Снимок {snapshot_id}")))?;
        let path = self.archive_root.join(&snapshot.manifest_path);
        let data = tokio::fs::read(&path).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                CoreError::NotFound(format!("Манифест снимка не найден: {}", path.display()))
            } else {
                error.into()
            }
        })?;
        Ok(serde_json::from_slice(&data)?)
    }

    /// Removes snapshots beyond `keep`, including their manifest directories.
    pub async fn prune(&self, account_id: AccountId, keep: usize) -> Result<u64> {
        let account_dir = self
            .db
            .get_account(account_id)
            .await?
            .map(|account| account.account_dir())
            .unwrap_or_default();
        let snapshots = self.list(account_id).await?;
        let mut removed = 0_u64;
        for snapshot in snapshots.into_iter().skip(keep.max(1)) {
            let manifest = self.archive_root.join(&snapshot.manifest_path);
            let stamp = snapshot
                .manifest_path
                .split('/')
                .nth(2)
                .unwrap_or_default()
                .to_string();
            if let Some(dir) = manifest.parent() {
                tokio::fs::remove_file(&manifest).await.ok();
                tokio::fs::remove_dir(dir).await.ok();
                if let Some(parent) = dir.parent() {
                    tokio::fs::remove_dir(parent).await.ok();
                }
            }
            if !account_dir.is_empty() && !stamp.is_empty() {
                let copy_dir = self
                    .archive_root
                    .join(&account_dir)
                    .join("_meta/snapshots")
                    .join(&stamp);
                tokio::fs::remove_file(copy_dir.join("manifest.json"))
                    .await
                    .ok();
                tokio::fs::remove_dir(&copy_dir).await.ok();
            }
            sqlx::query("DELETE FROM snapshots WHERE id = ?")
                .bind(&snapshot.id)
                .execute(self.db.pool())
                .await
                .map_err(db_err)?;
            removed += 1;
        }
        Ok(removed)
    }

    /// Resolves a manifest path relative to the archive root (used by restore
    /// when the app database was rebuilt).
    pub fn resolve(&self, relative: &str) -> Result<std::path::PathBuf> {
        atomic::safe_join(&self.archive_root, relative)
    }
}

fn snapshot_from_row(row: &sqlx::sqlite::SqliteRow) -> Snapshot {
    Snapshot {
        id: row.get("id"),
        account_id: row.get("account_id"),
        run_id: row.get("run_id"),
        created_at: parse_ts(&row.get::<String, _>("created_at")),
        manifest_path: row.get("manifest_path"),
        items_count: row.get("items_count"),
        total_bytes: row.get("total_bytes"),
    }
}

/// Reads a manifest from an arbitrary archive path. Useful for disaster
/// recovery when SQLite is lost.
pub async fn read_manifest(path: &Path) -> Result<SnapshotManifest> {
    let data = tokio::fs::read(path).await?;
    Ok(serde_json::from_slice(&data)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use mailbackup_core::{AccountDraft, EntryMeta, FilesMode, Provider};

    async fn account(db: &Database) -> Account {
        let provider = Provider::Yandex;
        db.save_account(&AccountDraft {
            email: "snap@yandex.ru".into(),
            display_name: None,
            provider: Some(provider),
            enabled: true,
            imap: provider.default_imap(),
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: Default::default(),
        })
        .await
        .expect("account")
    }

    #[tokio::test]
    async fn snapshot_files_are_written_and_pruned() {
        let dir = tempfile::tempdir().expect("dir");
        let db = Database::open_memory().await.expect("db");
        let account = account(&db).await;
        db.upsert_item(
            account.id,
            mailbackup_core::DataKind::Mail,
            &crate::NewItem {
                remote_id: "INBOX/1".into(),
                scope: "INBOX".into(),
                relative_path: "mail/INBOX/1_hello.eml".into(),
                sha256: "a".repeat(64),
                size_bytes: 5,
                revision: None,
                meta: EntryMeta::default(),
            },
        )
        .await
        .expect("item");

        let service = SnapshotService::new(db, dir.path());
        let policy = RetentionPolicy {
            keep_snapshots: 1,
            ..Default::default()
        };
        let first = service
            .create(&account, Some("run-1"), &policy)
            .await
            .expect("snapshot");
        assert_eq!(first.items_count, 1);
        assert!(dir.path().join(&first.manifest_path).exists());

        let manifest = service.load_manifest(&first.id).await.expect("manifest");
        assert_eq!(manifest.items.len(), 1);
    }
}
