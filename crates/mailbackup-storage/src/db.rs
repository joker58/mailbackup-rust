use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};

use mailbackup_core::{CoreError, Result};

const SCHEMA: &str = include_str!("../migrations/0001_init.sql");

/// Thin wrapper around an SQLite connection pool (WAL mode).
#[derive(Clone)]
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(30));
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await
            .map_err(db_err)?;
        let db = Self { pool };
        db.migrate().await?;
        Ok(db)
    }

    /// In-memory database used by unit tests. A single connection is required
    /// so every query sees the same `:memory:` database.
    pub async fn open_memory() -> Result<Self> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")
            .map_err(|error| CoreError::Database(error.to_string()))?
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(db_err)?;
        let db = Self { pool };
        db.migrate().await?;
        Ok(db)
    }

    pub async fn migrate(&self) -> Result<()> {
        sqlx::raw_sql(SCHEMA)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        self.ensure_search_schema().await?;
        self.ensure_account_schema().await?;
        Ok(())
    }

    /// Databases created before OAuth 2.0 IMAP support lack the `imap_auth`
    /// column. Existing rows default to app-password authentication.
    async fn ensure_account_schema(&self) -> Result<()> {
        let columns: Vec<String> = sqlx::query("PRAGMA table_info(accounts)")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?
            .iter()
            .map(|row| row.get::<String, _>("name"))
            .collect();
        if !columns.iter().any(|column| column == "imap_auth") {
            sqlx::raw_sql(
                "ALTER TABLE accounts ADD COLUMN imap_auth TEXT NOT NULL DEFAULT 'password'",
            )
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        }
        Ok(())
    }

    /// Adds the search columns/indexes to databases created before the archive
    /// browser existed. The archive itself is unchanged; this is a derived
    /// index and can always be rebuilt from the `.eml` files.
    async fn ensure_search_schema(&self) -> Result<()> {
        let columns: Vec<String> = sqlx::query("PRAGMA table_info(archive_items)")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?
            .iter()
            .map(|row| row.get::<String, _>("name"))
            .collect();
        let additions = [
            ("subject", "TEXT"),
            ("from_addr", "TEXT"),
            ("to_addr", "TEXT"),
            ("sent_at", "TEXT"),
            ("has_attachments", "INTEGER NOT NULL DEFAULT 0"),
            ("legal_hold", "INTEGER NOT NULL DEFAULT 0"),
        ];
        for (name, definition) in additions {
            if !columns.iter().any(|column| column == name) {
                sqlx::raw_sql(&format!(
                    "ALTER TABLE archive_items ADD COLUMN {name} {definition}"
                ))
                .execute(&self.pool)
                .await
                .map_err(db_err)?;
            }
        }
        sqlx::raw_sql(
            "CREATE VIRTUAL TABLE IF NOT EXISTS archive_fts USING fts5(\
             account_id UNINDEXED, kind UNINDEXED, subject, from_addr, to_addr, body, \
             tokenize = 'unicode61 remove_diacritics 2');\
             CREATE INDEX IF NOT EXISTS idx_items_subject ON archive_items(account_id, subject);\
             CREATE INDEX IF NOT EXISTS idx_items_from ON archive_items(account_id, from_addr);\
             CREATE INDEX IF NOT EXISTS idx_items_sent ON archive_items(account_id, sent_at);\
             CREATE TABLE IF NOT EXISTS retention_rules (\
                 id INTEGER PRIMARY KEY AUTOINCREMENT,\
                 account_id INTEGER REFERENCES accounts(id) ON DELETE CASCADE,\
                 kind TEXT,\
                 folder TEXT,\
                 deleted_remote_days INTEGER,\
                 enabled INTEGER NOT NULL DEFAULT 1,\
                 created_at TEXT NOT NULL,\
                 updated_at TEXT NOT NULL\
             );\
             INSERT OR REPLACE INTO schema_info(key, value) VALUES ('version', '2');",
        )
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn close(self) {
        self.pool.close().await;
    }

    pub async fn integrity_check(&self) -> Result<()> {
        let value: String = sqlx::query_scalar("PRAGMA integrity_check")
            .fetch_one(&self.pool)
            .await
            .map_err(db_err)?;
        if value.eq_ignore_ascii_case("ok") {
            Ok(())
        } else {
            Err(CoreError::database(format!(
                "SQLite integrity_check: {value}"
            )))
        }
    }
}

pub(crate) fn db_err(error: sqlx::Error) -> CoreError {
    CoreError::Database(error.to_string())
}

pub(crate) fn parse_ts(value: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value)
        .map(|value| value.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

pub(crate) fn ts(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) fn row_bool(row: &sqlx::sqlite::SqliteRow, column: &str) -> bool {
    row.get::<i64, _>(column) != 0
}

/// Helper for the many `SELECT … WHERE account_id = ?` queries.
pub(crate) async fn account_email(db: &Database, account_id: i64) -> Result<String> {
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM accounts WHERE id = ?")
        .bind(account_id)
        .fetch_optional(db.pool())
        .await
        .map_err(db_err)?;
    email.ok_or_else(|| CoreError::NotFound(format!("Ящик #{account_id}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migrations_are_idempotent() {
        let db = Database::open_memory().await.expect("db");
        db.migrate().await.expect("second migration");
        db.integrity_check().await.expect("integrity");
    }
}
