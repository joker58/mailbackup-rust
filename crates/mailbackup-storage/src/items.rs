use std::collections::{HashMap, HashSet};

use chrono::Utc;
use sqlx::{QueryBuilder, Row, Sqlite};

use mailbackup_core::{
    AccountId, ArchiveItem, DataKind, EntryMeta, ItemStatus, Result, SearchDocument,
};

use crate::db::{db_err, parse_ts, ts, Database};

#[derive(Debug, Clone)]
pub struct NewItem {
    pub remote_id: String,
    pub scope: String,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub revision: Option<String>,
    pub meta: EntryMeta,
}

#[derive(Debug, Clone, Copy)]
pub struct ItemUpsert {
    pub id: i64,
    pub was_new: bool,
    pub content_changed: bool,
}

#[derive(Debug, Clone)]
pub struct ChecksumRow {
    pub account_id: AccountId,
    pub kind: DataKind,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
}

fn item_from_row(row: &sqlx::sqlite::SqliteRow) -> ArchiveItem {
    let meta = row
        .get::<String, _>("meta_json")
        .parse::<serde_json::Value>()
        .ok()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    ArchiveItem {
        id: row.get("id"),
        account_id: row.get("account_id"),
        kind: DataKind::parse(&row.get::<String, _>("kind")).unwrap_or(DataKind::Mail),
        remote_id: row.get("remote_id"),
        scope: row.get("scope"),
        relative_path: row.get("relative_path"),
        sha256: row.get("sha256"),
        size_bytes: row.get("size_bytes"),
        revision: row.get("revision"),
        meta,
        status: ItemStatus::parse(&row.get::<String, _>("status")),
        legal_hold: row.get::<i64, _>("legal_hold") != 0,
        first_seen_at: parse_ts(&row.get::<String, _>("first_seen_at")),
        last_seen_at: parse_ts(&row.get::<String, _>("last_seen_at")),
        deleted_at: row
            .get::<Option<String>, _>("deleted_at")
            .as_deref()
            .map(parse_ts),
        verified_at: row
            .get::<Option<String>, _>("verified_at")
            .as_deref()
            .map(parse_ts),
    }
}

impl Database {
    pub async fn item_by_remote(
        &self,
        account_id: AccountId,
        kind: DataKind,
        remote_id: &str,
    ) -> Result<Option<ArchiveItem>> {
        let row = sqlx::query(
            "SELECT * FROM archive_items WHERE account_id = ? AND kind = ? AND remote_id = ?",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(remote_id)
        .fetch_optional(self.pool())
        .await
        .map_err(db_err)?;
        Ok(row.as_ref().map(item_from_row))
    }

    pub async fn item_by_path(
        &self,
        account_id: AccountId,
        kind: DataKind,
        relative_path: &str,
    ) -> Result<Option<ArchiveItem>> {
        let row = sqlx::query(
            "SELECT * FROM archive_items WHERE account_id = ? AND kind = ? AND relative_path = ?",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(relative_path)
        .fetch_optional(self.pool())
        .await
        .map_err(db_err)?;
        Ok(row.as_ref().map(item_from_row))
    }

    pub async fn upsert_item(
        &self,
        account_id: AccountId,
        kind: DataKind,
        item: &NewItem,
    ) -> Result<ItemUpsert> {
        let now = ts(Utc::now());
        let existing = self
            .item_by_remote(account_id, kind, &item.remote_id)
            .await?;
        let (was_new, content_changed) = match &existing {
            None => (true, true),
            Some(old) => (false, old.sha256 != item.sha256),
        };
        let meta_json = serde_json::to_string(&item.meta)?;
        let row: (i64,) = sqlx::query_as(
            "INSERT INTO archive_items (account_id, kind, remote_id, scope, relative_path, \
             sha256, size_bytes, revision, meta_json, status, first_seen_at, last_seen_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'present', ?, ?) \
             ON CONFLICT(account_id, kind, remote_id) DO UPDATE SET \
             scope = excluded.scope, relative_path = excluded.relative_path, \
             sha256 = excluded.sha256, size_bytes = excluded.size_bytes, \
             revision = excluded.revision, meta_json = excluded.meta_json, \
             status = 'present', last_seen_at = excluded.last_seen_at, deleted_at = NULL \
             RETURNING id",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(&item.remote_id)
        .bind(&item.scope)
        .bind(&item.relative_path)
        .bind(&item.sha256)
        .bind(item.size_bytes)
        .bind(&item.revision)
        .bind(&meta_json)
        .bind(&now)
        .bind(&now)
        .fetch_one(self.pool())
        .await
        .map_err(db_err)?;

        self.upsert_checksum(
            account_id,
            kind,
            &item.relative_path,
            &item.sha256,
            item.size_bytes,
        )
        .await?;

        Ok(ItemUpsert {
            id: row.0,
            was_new,
            content_changed,
        })
    }

    /// Updates the searchable metadata and the FTS5 document for one item.
    /// `item_id` is the `archive_items.id` and therefore the FTS `rowid`.
    pub async fn upsert_search(
        &self,
        account_id: AccountId,
        kind: DataKind,
        item_id: i64,
        document: &SearchDocument,
    ) -> Result<()> {
        let sent_at = document.sent_at.map(ts);
        let mut tx = self.pool().begin().await.map_err(db_err)?;
        sqlx::query(
            "UPDATE archive_items SET subject = ?, from_addr = ?, to_addr = ?, \
             sent_at = ?, has_attachments = ? WHERE id = ?",
        )
        .bind(&document.subject)
        .bind(&document.from)
        .bind(&document.to)
        .bind(&sent_at)
        .bind(i64::from(document.has_attachments))
        .bind(item_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        sqlx::query("DELETE FROM archive_fts WHERE rowid = ?")
            .bind(item_id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        if document.subject.is_some()
            || document.from.is_some()
            || document.to.is_some()
            || document.body.is_some()
        {
            sqlx::query(
                "INSERT INTO archive_fts(rowid, account_id, kind, subject, from_addr, to_addr, body) \
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(item_id)
            .bind(account_id)
            .bind(kind.as_str())
            .bind(&document.subject)
            .bind(&document.from)
            .bind(&document.to)
            .bind(&document.body)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }

    pub async fn update_meta(
        &self,
        account_id: AccountId,
        kind: DataKind,
        remote_id: &str,
        meta: &EntryMeta,
    ) -> Result<()> {
        let meta_json = serde_json::to_string(meta)?;
        sqlx::query(
            "UPDATE archive_items SET meta_json = ?, last_seen_at = ? \
             WHERE account_id = ? AND kind = ? AND remote_id = ?",
        )
        .bind(meta_json)
        .bind(ts(Utc::now()))
        .bind(account_id)
        .bind(kind.as_str())
        .bind(remote_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    /// Applies IMAP flag changes for one FETCH batch in a single transaction.
    /// Existing metadata is loaded once per chunk and unchanged messages are
    /// skipped instead of issuing a SELECT and UPDATE for every UID.
    pub async fn update_flags_batch(
        &self,
        account_id: AccountId,
        kind: DataKind,
        updates: &[(String, Vec<String>)],
    ) -> Result<usize> {
        if updates.is_empty() {
            return Ok(0);
        }
        let now = ts(Utc::now());
        let mut tx = self.pool().begin().await.map_err(db_err)?;
        let mut changed = 0_usize;
        for chunk in updates.chunks(400) {
            let mut query = QueryBuilder::<Sqlite>::new(
                "SELECT remote_id, meta_json FROM archive_items WHERE account_id = ",
            );
            query.push_bind(account_id);
            query.push(" AND kind = ").push_bind(kind.as_str());
            query.push(" AND remote_id IN (");
            {
                let mut separated = query.separated(", ");
                for (remote_id, _) in chunk {
                    separated.push_bind(remote_id);
                }
            }
            query.push(")");
            let rows = query.build().fetch_all(&mut *tx).await.map_err(db_err)?;
            let existing: HashMap<String, String> = rows
                .iter()
                .map(|row| {
                    (
                        row.get::<String, _>("remote_id"),
                        row.get::<String, _>("meta_json"),
                    )
                })
                .collect();
            for (remote_id, flags) in chunk {
                let Some(meta_json) = existing.get(remote_id) else {
                    continue;
                };
                let mut meta: EntryMeta = serde_json::from_str(meta_json).unwrap_or_default();
                if meta.flags == *flags {
                    continue;
                }
                meta.flags = flags.clone();
                let new_meta = serde_json::to_string(&meta)?;
                sqlx::query(
                    "UPDATE archive_items SET meta_json = ?, last_seen_at = ? \
                     WHERE account_id = ? AND kind = ? AND remote_id = ?",
                )
                .bind(new_meta)
                .bind(&now)
                .bind(account_id)
                .bind(kind.as_str())
                .bind(remote_id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
                changed += 1;
            }
        }
        tx.commit().await.map_err(db_err)?;
        Ok(changed)
    }

    pub async fn list_items(
        &self,
        account_id: AccountId,
        kind: Option<DataKind>,
        include_deleted: bool,
    ) -> Result<Vec<ArchiveItem>> {
        let mut sql = String::from("SELECT * FROM archive_items WHERE account_id = ?");
        if kind.is_some() {
            sql.push_str(" AND kind = ?");
        }
        if !include_deleted {
            sql.push_str(" AND status != 'deleted_remote'");
        }
        sql.push_str(" ORDER BY relative_path");
        let mut query = sqlx::query(&sql).bind(account_id);
        if let Some(kind) = kind {
            query = query.bind(kind.as_str());
        }
        let rows = query.fetch_all(self.pool()).await.map_err(db_err)?;
        Ok(rows.iter().map(item_from_row).collect())
    }

    pub async fn list_present_items(&self, account_id: AccountId) -> Result<Vec<ArchiveItem>> {
        let rows = sqlx::query(
            "SELECT * FROM archive_items WHERE account_id = ? AND status != 'deleted_remote' \
             ORDER BY kind, relative_path",
        )
        .bind(account_id)
        .fetch_all(self.pool())
        .await
        .map_err(db_err)?;
        Ok(rows.iter().map(item_from_row).collect())
    }

    /// Marks all locally missing files for repair. Used when the account
    /// folder was deleted outside the app; IMAP cursors alone would otherwise
    /// say "already downloaded" and skip every message.
    pub async fn mark_all_missing(&self, account_id: AccountId) -> Result<u64> {
        let result = sqlx::query(
            "UPDATE archive_items SET status = 'missing', verified_at = NULL \
             WHERE account_id = ? AND status != 'deleted_remote'",
        )
        .bind(account_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(result.rows_affected())
    }

    pub async fn mark_missing_kind(&self, account_id: AccountId, kind: DataKind) -> Result<u64> {
        let result = sqlx::query(
            "UPDATE archive_items SET status = 'missing', verified_at = NULL \
             WHERE account_id = ? AND kind = ? AND status != 'deleted_remote'",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(result.rows_affected())
    }

    pub async fn needs_repair(&self, account_id: AccountId, kind: DataKind) -> Result<Vec<String>> {
        let rows = sqlx::query_scalar::<_, String>(
            "SELECT remote_id FROM archive_items WHERE account_id = ? AND kind = ? \
             AND status IN ('corrupt', 'missing') ORDER BY remote_id",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .fetch_all(self.pool())
        .await
        .map_err(db_err)?;
        Ok(rows)
    }

    pub async fn mark_missing(
        &self,
        account_id: AccountId,
        kind: DataKind,
        seen_remote_ids: &HashSet<String>,
    ) -> Result<u64> {
        let mut tx = self.pool().begin().await.map_err(db_err)?;
        sqlx::query("CREATE TEMP TABLE IF NOT EXISTS _mb_seen (remote_id TEXT PRIMARY KEY)")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query("DELETE FROM _mb_seen")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;

        let seen: Vec<&String> = seen_remote_ids.iter().collect();
        for chunk in seen.chunks(500) {
            let mut builder: QueryBuilder<Sqlite> =
                QueryBuilder::new("INSERT OR IGNORE INTO _mb_seen (remote_id) ");
            builder.push_values(chunk, |mut bind, remote_id| {
                bind.push_bind(remote_id.as_str());
            });
            builder.build().execute(&mut *tx).await.map_err(db_err)?;
        }

        let result = sqlx::query(
            "UPDATE archive_items SET status = 'deleted_remote', deleted_at = ? \
             WHERE account_id = ? AND kind = ? AND status = 'present' \
             AND remote_id NOT IN (SELECT remote_id FROM _mb_seen)",
        )
        .bind(ts(Utc::now()))
        .bind(account_id)
        .bind(kind.as_str())
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(result.rows_affected())
    }

    pub async fn set_item_status_by_path(
        &self,
        account_id: AccountId,
        kind: DataKind,
        relative_path: &str,
        status: ItemStatus,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE archive_items SET status = ?, verified_at = ? \
             WHERE account_id = ? AND kind = ? AND relative_path = ?",
        )
        .bind(status.as_str())
        .bind(ts(Utc::now()))
        .bind(account_id)
        .bind(kind.as_str())
        .bind(relative_path)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn mark_for_redownload(&self, account_id: AccountId) -> Result<u64> {
        let result = sqlx::query(
            "UPDATE archive_items SET status = 'missing' WHERE account_id = ? \
             AND status = 'corrupt'",
        )
        .bind(account_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(result.rows_affected())
    }

    pub async fn count_items(&self, account_id: AccountId) -> Result<i64> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM archive_items WHERE account_id = ? AND status = 'present'",
        )
        .bind(account_id)
        .fetch_one(self.pool())
        .await
        .map_err(db_err)?;
        Ok(count)
    }

    /// Number of archived mail items and their total size (all archive states,
    /// including messages that were later deleted on the server but retained
    /// by the retention policy).
    pub async fn mail_stats(&self, account_id: AccountId) -> Result<(i64, i64)> {
        let row: (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM archive_items \
             WHERE account_id = ? AND kind = 'mail'",
        )
        .bind(account_id)
        .fetch_one(self.pool())
        .await
        .map_err(db_err)?;
        Ok(row)
    }

    pub async fn insert_version(
        &self,
        item_id: i64,
        sha256: &str,
        relative_path: &str,
        size_bytes: i64,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO item_versions (item_id, sha256, relative_path, size_bytes, captured_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(item_id)
        .bind(sha256)
        .bind(relative_path)
        .bind(size_bytes)
        .bind(ts(Utc::now()))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    /// Returns version paths that fall outside the retention window, oldest
    /// first. The caller deletes the files and then calls `delete_versions`.
    pub async fn expired_versions(&self, item_id: i64, keep: usize) -> Result<Vec<String>> {
        let rows = sqlx::query(
            "SELECT relative_path FROM item_versions WHERE item_id = ? \
             ORDER BY captured_at DESC, id DESC",
        )
        .bind(item_id)
        .fetch_all(self.pool())
        .await
        .map_err(db_err)?;
        let paths: Vec<String> = rows
            .iter()
            .map(|row| row.get::<String, _>("relative_path"))
            .collect();
        Ok(paths.into_iter().skip(keep).collect())
    }

    pub async fn delete_versions(&self, item_id: i64, paths: &[String]) -> Result<()> {
        for path in paths {
            sqlx::query("DELETE FROM item_versions WHERE item_id = ? AND relative_path = ?")
                .bind(item_id)
                .bind(path)
                .execute(self.pool())
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub async fn upsert_checksum(
        &self,
        account_id: AccountId,
        kind: DataKind,
        relative_path: &str,
        sha256: &str,
        size_bytes: i64,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO checksums (account_id, kind, relative_path, sha256, size_bytes, created_at) \
             VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(account_id, kind, relative_path) DO UPDATE SET \
             sha256 = excluded.sha256, size_bytes = excluded.size_bytes, created_at = excluded.created_at",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(relative_path)
        .bind(sha256)
        .bind(size_bytes)
        .bind(ts(Utc::now()))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn delete_checksum(
        &self,
        account_id: AccountId,
        kind: DataKind,
        relative_path: &str,
    ) -> Result<()> {
        sqlx::query(
            "DELETE FROM checksums WHERE account_id = ? AND kind = ? AND relative_path = ?",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(relative_path)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn mark_checksum_verified(
        &self,
        account_id: AccountId,
        kind: DataKind,
        relative_path: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE checksums SET verified_at = ? WHERE account_id = ? AND kind = ? \
             AND relative_path = ?",
        )
        .bind(ts(Utc::now()))
        .bind(account_id)
        .bind(kind.as_str())
        .bind(relative_path)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn list_checksums(
        &self,
        account_id: AccountId,
        include_files: bool,
    ) -> Result<Vec<ChecksumRow>> {
        let sql = if include_files {
            "SELECT account_id, kind, relative_path, sha256, size_bytes FROM checksums \
             WHERE account_id = ? ORDER BY kind, relative_path"
        } else {
            "SELECT account_id, kind, relative_path, sha256, size_bytes FROM checksums \
             WHERE account_id = ? AND kind != 'files' ORDER BY kind, relative_path"
        };
        let rows = sqlx::query(sql)
            .bind(account_id)
            .fetch_all(self.pool())
            .await
            .map_err(db_err)?;
        Ok(rows
            .iter()
            .map(|row| ChecksumRow {
                account_id: row.get("account_id"),
                kind: DataKind::parse(&row.get::<String, _>("kind")).unwrap_or(DataKind::Mail),
                relative_path: row.get("relative_path"),
                sha256: row.get("sha256"),
                size_bytes: row.get("size_bytes"),
            })
            .collect())
    }

    pub async fn delete_item(&self, item_id: i64) -> Result<()> {
        sqlx::query("DELETE FROM archive_items WHERE id = ?")
            .bind(item_id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn delete_item_by_path(
        &self,
        account_id: AccountId,
        kind: DataKind,
        relative_path: &str,
    ) -> Result<()> {
        sqlx::query(
            "DELETE FROM archive_items WHERE account_id = ? AND kind = ? AND relative_path = ?",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(relative_path)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    async fn account(db: &Database) -> i64 {
        db.list_accounts(false)
            .await
            .unwrap()
            .first()
            .map(|account| account.id)
            .unwrap_or_else(|| panic!("account expected"))
    }

    #[tokio::test]
    async fn upsert_and_mark_missing() {
        let db = Database::open_memory().await.expect("db");
        let draft = mailbackup_core::AccountDraft {
            email: "items@example.org".into(),
            display_name: None,
            provider: Some(mailbackup_core::Provider::Generic),
            enabled: true,
            imap: mailbackup_core::ImapConfig::default(),
            webdav: Default::default(),
            files_mode: Default::default(),
            caldav: Default::default(),
            carddav: Default::default(),
            secrets: Default::default(),
        };
        db.save_account(&draft).await.expect("account");
        let account_id = account(&db).await;

        let item = NewItem {
            remote_id: "INBOX/1".into(),
            scope: "INBOX".into(),
            relative_path: "mail/INBOX/1_hello.eml".into(),
            sha256: "aaa".into(),
            size_bytes: 3,
            revision: None,
            meta: EntryMeta {
                folder: Some("INBOX".into()),
                uid: Some(1),
                ..Default::default()
            },
        };
        let inserted = db
            .upsert_item(account_id, DataKind::Mail, &item)
            .await
            .expect("insert");
        assert!(inserted.was_new);

        let updated = db
            .upsert_item(account_id, DataKind::Mail, &item)
            .await
            .expect("update");
        assert!(!updated.was_new);
        assert!(!updated.content_changed);

        let mut seen = HashSet::new();
        seen.insert("INBOX/1".to_string());
        assert_eq!(
            db.mark_missing(account_id, DataKind::Mail, &seen)
                .await
                .expect("no missing"),
            0
        );

        assert_eq!(
            db.mark_missing(account_id, DataKind::Mail, &HashSet::new())
                .await
                .expect("missing"),
            1
        );
        let items = db
            .list_items(account_id, Some(DataKind::Mail), false)
            .await
            .expect("list");
        assert!(items.is_empty());
    }

    #[tokio::test]
    async fn update_flags_batch_skips_unchanged_and_unknown_items() {
        let db = Database::open_memory().await.expect("db");
        let draft = mailbackup_core::AccountDraft {
            email: "flags@example.org".into(),
            display_name: None,
            provider: Some(mailbackup_core::Provider::Generic),
            enabled: true,
            imap: mailbackup_core::ImapConfig::default(),
            webdav: Default::default(),
            files_mode: Default::default(),
            caldav: Default::default(),
            carddav: Default::default(),
            secrets: Default::default(),
        };
        db.save_account(&draft).await.expect("account");
        let account_id = account(&db).await;
        for (remote_id, flags) in [("INBOX/1#3", vec!["\\Seen"]), ("INBOX/2#3", vec!["\\Seen"])] {
            let item = NewItem {
                remote_id: remote_id.into(),
                scope: "INBOX".into(),
                relative_path: format!("mail/INBOX/{remote_id}.eml"),
                sha256: remote_id.into(),
                size_bytes: 1,
                revision: None,
                meta: EntryMeta {
                    flags: flags.into_iter().map(str::to_string).collect(),
                    ..Default::default()
                },
            };
            db.upsert_item(account_id, DataKind::Mail, &item)
                .await
                .expect("insert");
        }

        let changed = db
            .update_flags_batch(
                account_id,
                DataKind::Mail,
                &[
                    (
                        "INBOX/1#3".into(),
                        vec!["\\Seen".into(), "\\Flagged".into()],
                    ),
                    ("INBOX/2#3".into(), vec!["\\Seen".into()]),
                    ("INBOX/3#3".into(), vec!["\\Seen".into()]),
                ],
            )
            .await
            .expect("batch update");
        assert_eq!(changed, 1);
        let items = db
            .list_items(account_id, Some(DataKind::Mail), true)
            .await
            .expect("list");
        let first = items
            .iter()
            .find(|item| item.remote_id == "INBOX/1#3")
            .expect("first");
        assert_eq!(first.meta.flags, vec!["\\Seen", "\\Flagged"]);
        let second = items
            .iter()
            .find(|item| item.remote_id == "INBOX/2#3")
            .expect("second");
        assert_eq!(second.meta.flags, vec!["\\Seen"]);
    }
}
