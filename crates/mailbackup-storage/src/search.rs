use chrono::{DateTime, Utc};
use sqlx::Row;

use mailbackup_core::{
    AccountId, ArchiveFolderSummary, ArchiveItemSummary, ArchiveQuery, ArchiveSearchPage, DataKind,
    Result,
};

use crate::db::{db_err, parse_ts, Database};

fn optional_ts(value: Option<String>) -> Option<DateTime<Utc>> {
    value.as_deref().map(parse_ts)
}

fn fts_query(text: &str) -> Option<String> {
    let terms: Vec<String> = text
        .split_whitespace()
        .filter_map(|term| {
            let cleaned: String = term
                .chars()
                .filter(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '@' | '.'))
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("\"{}\"*", cleaned.replace('"', "")))
            }
        })
        .collect();
    (!terms.is_empty()).then(|| terms.join(" AND "))
}

fn summary_from_row(row: &sqlx::sqlite::SqliteRow) -> ArchiveItemSummary {
    ArchiveItemSummary {
        id: row.get("id"),
        kind: DataKind::parse(&row.get::<String, _>("kind")).unwrap_or(DataKind::Mail),
        remote_id: row.get("remote_id"),
        scope: row.get("scope"),
        relative_path: row.get("relative_path"),
        subject: row.get("subject"),
        from: row.get("from_addr"),
        to: row.get("to_addr"),
        sent_at: optional_ts(row.get("sent_at")),
        size_bytes: row.get("size_bytes"),
        has_attachments: row.get::<i64, _>("has_attachments") != 0,
        preview: row.try_get("preview").ok(),
        legal_hold: row.get::<i64, _>("legal_hold") != 0,
    }
}

impl Database {
    pub async fn archive_folders(
        &self,
        account_id: AccountId,
        kind: DataKind,
    ) -> Result<Vec<ArchiveFolderSummary>> {
        let rows = sqlx::query(
            "SELECT scope, COUNT(*) AS count, COALESCE(SUM(size_bytes), 0) AS bytes \
             FROM archive_items WHERE account_id = ? AND kind = ? \
             AND status IN ('present', 'deleted_remote') GROUP BY scope ORDER BY scope",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .fetch_all(self.pool())
        .await
        .map_err(db_err)?;
        Ok(rows
            .iter()
            .map(|row| ArchiveFolderSummary {
                scope: row.get("scope"),
                count: row.get("count"),
                bytes: row.get("bytes"),
            })
            .collect())
    }

    pub async fn archive_search(&self, query: &ArchiveQuery) -> Result<ArchiveSearchPage> {
        let fts = query.text.as_deref().and_then(fts_query);
        let limit = query.limit.unwrap_or(50).clamp(1, 200);
        let offset = query.offset.unwrap_or(0).max(0);
        let mut joins = String::new();
        let mut conditions = vec![
            "i.account_id = ?".to_string(),
            "i.status IN ('present', 'deleted_remote')".to_string(),
        ];
        if fts.is_some() {
            joins.push_str(" JOIN archive_fts ON archive_fts.rowid = i.id");
            conditions.push("archive_fts MATCH ?".to_string());
        }
        if query.kind.is_some() {
            conditions.push("i.kind = ?".to_string());
        }
        if query
            .folder
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        {
            conditions.push("i.scope = ?".to_string());
        }
        if query
            .subject
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        {
            conditions.push("i.subject LIKE ?".to_string());
        }
        if query.from.as_deref().is_some_and(|value| !value.is_empty()) {
            conditions.push("i.from_addr LIKE ?".to_string());
        }
        if query.to.as_deref().is_some_and(|value| !value.is_empty()) {
            conditions.push("i.to_addr LIKE ?".to_string());
        }
        if query
            .date_from
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        {
            conditions.push("COALESCE(i.sent_at, i.first_seen_at) >= ?".to_string());
        }
        if query
            .date_to
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        {
            conditions.push("COALESCE(i.sent_at, i.first_seen_at) <= ?".to_string());
        }
        let where_sql = conditions.join(" AND ");
        let order_sql = match query.sort.as_deref().unwrap_or("date_desc") {
            "date_asc" => "COALESCE(i.sent_at, i.first_seen_at) ASC, i.id ASC",
            "size_desc" => "i.size_bytes DESC, i.id DESC",
            "size_asc" => "i.size_bytes ASC, i.id ASC",
            "subject_asc" => "i.subject COLLATE NOCASE ASC, i.id ASC",
            "subject_desc" => "i.subject COLLATE NOCASE DESC, i.id DESC",
            "sender_asc" => "i.from_addr COLLATE NOCASE ASC, i.id ASC",
            "sender_desc" => "i.from_addr COLLATE NOCASE DESC, i.id DESC",
            _ => "COALESCE(i.sent_at, i.first_seen_at) DESC, i.id DESC",
        };
        let count_sql =
            format!("SELECT COUNT(*) AS total FROM archive_items i{joins} WHERE {where_sql}");
        let preview_sql = if fts.is_some() {
            "snippet(archive_fts, 3, '[', ']', '…', 24)"
        } else {
            "NULL"
        };
        let list_sql = format!(
            "SELECT i.id, i.kind, i.remote_id, i.scope, i.relative_path, i.subject, \
             i.from_addr, i.to_addr, COALESCE(i.sent_at, i.first_seen_at) AS sent_at, \
             i.size_bytes, i.has_attachments, i.legal_hold, {preview_sql} AS preview \
             FROM archive_items i{joins} WHERE {where_sql} \
             ORDER BY {order_sql} LIMIT ? OFFSET ?"
        );

        let mut count = sqlx::query(&count_sql).bind(query.account_id);
        if let Some(fts) = &fts {
            count = count.bind(fts);
        }
        if let Some(kind) = query.kind {
            count = count.bind(kind.as_str());
        }
        if let Some(folder) = &query.folder {
            count = count.bind(folder);
        }
        if let Some(subject) = &query.subject {
            count = count.bind(format!("%{subject}%"));
        }
        if let Some(from) = &query.from {
            count = count.bind(format!("%{from}%"));
        }
        if let Some(to) = &query.to {
            count = count.bind(format!("%{to}%"));
        }
        if let Some(date_from) = &query.date_from {
            count = count.bind(date_from);
        }
        if let Some(date_to) = &query.date_to {
            count = count.bind(date_to);
        }
        let total: i64 = count
            .fetch_one(self.pool())
            .await
            .map_err(db_err)?
            .get("total");

        let mut list = sqlx::query(&list_sql).bind(query.account_id);
        if let Some(fts) = &fts {
            list = list.bind(fts);
        }
        if let Some(kind) = query.kind {
            list = list.bind(kind.as_str());
        }
        if let Some(folder) = &query.folder {
            list = list.bind(folder);
        }
        if let Some(subject) = &query.subject {
            list = list.bind(format!("%{subject}%"));
        }
        if let Some(from) = &query.from {
            list = list.bind(format!("%{from}%"));
        }
        if let Some(to) = &query.to {
            list = list.bind(format!("%{to}%"));
        }
        if let Some(date_from) = &query.date_from {
            list = list.bind(date_from);
        }
        if let Some(date_to) = &query.date_to {
            list = list.bind(date_to);
        }
        let rows = list
            .bind(limit)
            .bind(offset)
            .fetch_all(self.pool())
            .await
            .map_err(db_err)?;
        Ok(ArchiveSearchPage {
            total,
            items: rows.iter().map(summary_from_row).collect(),
        })
    }

    pub async fn set_legal_hold(
        &self,
        account_id: AccountId,
        remote_ids: &[String],
        hold: bool,
    ) -> Result<u64> {
        let mut updated = 0_u64;
        for remote_id in remote_ids {
            updated += sqlx::query(
                "UPDATE archive_items SET legal_hold = ? WHERE account_id = ? AND remote_id = ?",
            )
            .bind(i64::from(hold))
            .bind(account_id)
            .bind(remote_id)
            .execute(self.pool())
            .await
            .map_err(db_err)?
            .rows_affected();
        }
        Ok(updated)
    }

    pub async fn archive_summary(
        &self,
        account_id: AccountId,
        remote_id: &str,
    ) -> Result<Option<ArchiveItemSummary>> {
        let row = sqlx::query(
            "SELECT id, kind, remote_id, scope, relative_path, subject, from_addr, to_addr, \
             COALESCE(sent_at, first_seen_at) AS sent_at, size_bytes, has_attachments, \
             legal_hold, NULL AS preview \
             FROM archive_items WHERE account_id = ? AND remote_id = ?",
        )
        .bind(account_id)
        .bind(remote_id)
        .fetch_optional(self.pool())
        .await
        .map_err(db_err)?;
        Ok(row.as_ref().map(summary_from_row))
    }
}
