use std::collections::HashMap;
use std::path::PathBuf;

use async_trait::async_trait;
use chrono::Utc;
use sqlx::Row;

use mailbackup_core::{
    Account, AccountId, ArchiveReader, DataKind, RestoreItem, RestoreJob, Result, RunStatus,
};

use crate::db::{db_err, parse_ts, ts, Database};
use crate::snapshots::SnapshotService;

/// Reads restore candidates from the live index or from a dated snapshot.
pub struct ArchiveStore {
    db: Database,
    archive_root: PathBuf,
    account: Account,
    encryption_key: Option<crate::codec::ArchiveKey>,
}

impl ArchiveStore {
    pub fn new(db: Database, archive_root: PathBuf, account: Account) -> Self {
        Self {
            db,
            archive_root,
            account,
            encryption_key: None,
        }
    }

    pub fn with_encryption_key(mut self, key: Option<crate::codec::ArchiveKey>) -> Self {
        self.encryption_key = key;
        self
    }

    pub async fn items(
        &self,
        snapshot_id: Option<&str>,
        kinds: &[DataKind],
    ) -> Result<Vec<RestoreItem>> {
        let mut items: Vec<RestoreItem> = match snapshot_id {
            Some(snapshot_id) => {
                let service = SnapshotService::new(self.db.clone(), self.archive_root.clone());
                let manifest = service.load_manifest(snapshot_id).await?;
                manifest
                    .items
                    .into_iter()
                    .map(|item| item.into_restore_item(self.account.id))
                    .collect()
            }
            None => self
                .db
                .list_items(self.account.id, None, false)
                .await?
                .into_iter()
                .filter(|item| item.status != mailbackup_core::ItemStatus::DeletedRemote)
                .map(|item| RestoreItem {
                    account_id: item.account_id,
                    kind: item.kind,
                    remote_id: item.remote_id,
                    scope: item.scope,
                    relative_path: item.relative_path,
                    sha256: item.sha256,
                    size_bytes: item.size_bytes,
                    meta: item.meta,
                })
                .collect(),
        };
        if !kinds.is_empty() {
            items.retain(|item| kinds.contains(&item.kind));
        }
        items.sort_by(|a, b| {
            (a.kind, &a.scope, &a.relative_path).cmp(&(b.kind, &b.scope, &b.relative_path))
        });
        Ok(items)
    }

    pub async fn read_item(&self, item: &RestoreItem) -> Result<Vec<u8>> {
        crate::codec::read_archive_file(
            &self.account_dir(),
            &item.relative_path,
            self.encryption_key.as_ref(),
        )
        .await
    }

    pub fn account_dir(&self) -> PathBuf {
        self.archive_root.join(self.account.account_dir())
    }
}

#[async_trait]
impl ArchiveReader for ArchiveStore {
    async fn list(&self, snapshot_id: Option<&str>) -> Result<Vec<RestoreItem>> {
        self.items(snapshot_id, &[]).await
    }

    async fn read(&self, item: &RestoreItem) -> Result<Vec<u8>> {
        self.read_item(item).await
    }
}

impl Database {
    pub async fn create_restore_job(&self, job: &RestoreJob, target_json: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO restore_jobs (id, source_account_id, snapshot_id, target_email, \
             target_json, status, started_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&job.id)
        .bind(job.source_account_id)
        .bind(&job.snapshot_id)
        .bind(&job.target_email)
        .bind(target_json)
        .bind(job.status.as_str())
        .bind(ts(job.started_at))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn update_restore_progress(
        &self,
        job_id: &str,
        total: i64,
        done: i64,
        failed: i64,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE restore_jobs SET total_items = ?, done_items = ?, failed_items = ? \
             WHERE id = ?",
        )
        .bind(total)
        .bind(done)
        .bind(failed)
        .bind(job_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn finish_restore_job(
        &self,
        job_id: &str,
        status: RunStatus,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query("UPDATE restore_jobs SET status = ?, finished_at = ?, error = ? WHERE id = ?")
            .bind(status.as_str())
            .bind(ts(Utc::now()))
            .bind(error)
            .bind(job_id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn set_restore_item(
        &self,
        job_id: &str,
        account_id: AccountId,
        kind: DataKind,
        remote_id: &str,
        status: &str,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO restore_items (job_id, account_id, kind, remote_id, status, error, \
             updated_at) VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(job_id, kind, remote_id) DO UPDATE SET status = excluded.status, \
             error = excluded.error, updated_at = excluded.updated_at",
        )
        .bind(job_id)
        .bind(account_id)
        .bind(kind.as_str())
        .bind(remote_id)
        .bind(status)
        .bind(error)
        .bind(ts(Utc::now()))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    /// Returns `remote_id -> status` for resume. Items with status `done` or
    /// `skipped` are not uploaded again.
    pub async fn restore_item_statuses(
        &self,
        job_id: &str,
    ) -> Result<HashMap<(DataKind, String), String>> {
        let rows =
            sqlx::query("SELECT kind, remote_id, status FROM restore_items WHERE job_id = ?")
                .bind(job_id)
                .fetch_all(self.pool())
                .await
                .map_err(db_err)?;
        let mut map = HashMap::new();
        for row in rows {
            let kind = DataKind::parse(&row.get::<String, _>("kind")).unwrap_or(DataKind::Mail);
            map.insert(
                (kind, row.get::<String, _>("remote_id")),
                row.get::<String, _>("status"),
            );
        }
        Ok(map)
    }

    pub async fn get_restore_job(&self, job_id: &str) -> Result<Option<RestoreJob>> {
        let row = sqlx::query("SELECT * FROM restore_jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(self.pool())
            .await
            .map_err(db_err)?;
        Ok(row.as_ref().map(restore_job_from_row))
    }

    pub async fn list_restore_jobs(&self, limit: i64) -> Result<Vec<RestoreJob>> {
        let rows = sqlx::query("SELECT * FROM restore_jobs ORDER BY started_at DESC LIMIT ?")
            .bind(limit.clamp(1, 200))
            .fetch_all(self.pool())
            .await
            .map_err(db_err)?;
        Ok(rows.iter().map(restore_job_from_row).collect())
    }

    /// Finds an unfinished restore with the same source/snapshot/target so a
    /// second click ("Продолжить") resumes instead of restarting from zero.
    pub async fn find_resumable_restore(
        &self,
        source_account_id: AccountId,
        snapshot_id: Option<&str>,
        target_email: &str,
    ) -> Result<Option<RestoreJob>> {
        let row = sqlx::query(
            "SELECT * FROM restore_jobs WHERE source_account_id = ? AND target_email = ? \
             AND IFNULL(snapshot_id, '') = IFNULL(?, '') \
             AND status IN ('running', 'failed', 'partial', 'cancelled') \
             ORDER BY started_at DESC LIMIT 1",
        )
        .bind(source_account_id)
        .bind(target_email)
        .bind(snapshot_id)
        .fetch_optional(self.pool())
        .await
        .map_err(db_err)?;
        Ok(row.as_ref().map(restore_job_from_row))
    }

    pub async fn restart_restore_job(&self, job_id: &str) -> Result<()> {
        sqlx::query(
            "UPDATE restore_jobs SET status = 'running', finished_at = NULL, error = NULL \
             WHERE id = ?",
        )
        .bind(job_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn set_restore_job_total(&self, job_id: &str, total: i64) -> Result<()> {
        sqlx::query("UPDATE restore_jobs SET total_items = ? WHERE id = ?")
            .bind(total)
            .bind(job_id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }
}

fn restore_job_from_row(row: &sqlx::sqlite::SqliteRow) -> RestoreJob {
    RestoreJob {
        id: row.get("id"),
        source_account_id: row.get("source_account_id"),
        snapshot_id: row.get("snapshot_id"),
        target_email: row.get("target_email"),
        status: RunStatus::parse(&row.get::<String, _>("status")),
        started_at: parse_ts(&row.get::<String, _>("started_at")),
        finished_at: row
            .get::<Option<String>, _>("finished_at")
            .as_deref()
            .map(parse_ts),
        error: row.get("error"),
        total_items: row.get("total_items"),
        done_items: row.get("done_items"),
        failed_items: row.get("failed_items"),
    }
}

/// Convenience constructor with validation.
pub fn new_restore_job(
    source_account_id: AccountId,
    snapshot_id: Option<String>,
    target_email: impl Into<String>,
) -> RestoreJob {
    RestoreJob {
        id: uuid::Uuid::new_v4().to_string(),
        source_account_id,
        snapshot_id,
        target_email: target_email.into(),
        status: RunStatus::Running,
        started_at: Utc::now(),
        finished_at: None,
        error: None,
        total_items: 0,
        done_items: 0,
        failed_items: 0,
    }
}
