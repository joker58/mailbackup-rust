use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use mailbackup_core::{AccountId, DataKind, Result, SyncState};

use crate::db::{db_err, ts, Database};
use chrono::Utc;

/// SQLite-backed cursor store. One instance is created per account; the data
/// kind is passed per call so the same object can serve all four syncs.
pub struct DbSyncState {
    db: Database,
    account_id: AccountId,
}

impl DbSyncState {
    pub fn new(db: Database, account_id: AccountId) -> Self {
        Self { db, account_id }
    }
}

impl Database {
    /// Clears all cursors of one kind for an account ("full re-sync").
    pub async fn clear_sync_state(&self, account_id: AccountId, kind: DataKind) -> Result<()> {
        sqlx::query("DELETE FROM sync_state WHERE account_id = ? AND kind = ?")
            .bind(account_id)
            .bind(kind.as_str())
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }
}

#[async_trait]
impl SyncState for DbSyncState {
    async fn get_cursor(&self, kind: DataKind, scope: &str) -> Result<Option<Value>> {
        let row: Option<String> = sqlx::query_scalar(
            "SELECT cursor_json FROM sync_state WHERE account_id = ? AND kind = ? AND scope = ?",
        )
        .bind(self.account_id)
        .bind(kind.as_str())
        .bind(scope)
        .fetch_optional(self.db.pool())
        .await
        .map_err(db_err)?;
        Ok(row.and_then(|json| serde_json::from_str(&json).ok()))
    }

    async fn set_cursor(&self, kind: DataKind, scope: &str, cursor: &Value) -> Result<()> {
        let json = serde_json::to_string(cursor)?;
        sqlx::query(
            "INSERT INTO sync_state (account_id, kind, scope, cursor_json, updated_at) \
             VALUES (?, ?, ?, ?, ?) ON CONFLICT(account_id, kind, scope) DO UPDATE SET \
             cursor_json = excluded.cursor_json, updated_at = excluded.updated_at",
        )
        .bind(self.account_id)
        .bind(kind.as_str())
        .bind(scope)
        .bind(json)
        .bind(ts(Utc::now()))
        .execute(self.db.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    async fn list_cursors(&self, kind: DataKind) -> Result<HashMap<String, Value>> {
        let rows = sqlx::query(
            "SELECT scope, cursor_json FROM sync_state WHERE account_id = ? AND kind = ?",
        )
        .bind(self.account_id)
        .bind(kind.as_str())
        .fetch_all(self.db.pool())
        .await
        .map_err(db_err)?;
        let mut result = HashMap::new();
        for row in rows {
            use sqlx::Row;
            let scope: String = row.get("scope");
            let json: String = row.get("cursor_json");
            if let Ok(value) = serde_json::from_str(&json) {
                result.insert(scope, value);
            }
        }
        Ok(result)
    }

    async fn clear(&self, kind: DataKind) -> Result<()> {
        sqlx::query("DELETE FROM sync_state WHERE account_id = ? AND kind = ?")
            .bind(self.account_id)
            .bind(kind.as_str())
            .execute(self.db.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }
}
