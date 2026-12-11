use chrono::Utc;
use sqlx::Row;

use mailbackup_core::{DataKind, Result, RetentionRule};

use crate::db::{db_err, ts, Database};

fn rule_from_row(row: &sqlx::sqlite::SqliteRow) -> RetentionRule {
    RetentionRule {
        id: row.get("id"),
        account_id: row.get("account_id"),
        kind: row
            .get::<Option<String>, _>("kind")
            .as_deref()
            .and_then(DataKind::parse),
        folder: row.get("folder"),
        deleted_remote_days: row
            .get::<Option<i64>, _>("deleted_remote_days")
            .map(|value| value.max(0) as u32),
        enabled: row.get::<i64, _>("enabled") != 0,
    }
}

impl Database {
    pub async fn list_retention_rules(&self) -> Result<Vec<RetentionRule>> {
        let rows = sqlx::query(
            "SELECT id, account_id, kind, folder, deleted_remote_days, enabled \
             FROM retention_rules ORDER BY id",
        )
        .fetch_all(self.pool())
        .await
        .map_err(db_err)?;
        Ok(rows.iter().map(rule_from_row).collect())
    }

    pub async fn save_retention_rule(&self, rule: &RetentionRule) -> Result<RetentionRule> {
        let now = ts(Utc::now());
        let kind = rule.kind.map(|kind| kind.as_str().to_string());
        let folder = rule
            .folder
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if rule.id == 0 {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO retention_rules (account_id, kind, folder, deleted_remote_days, \
                 enabled, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(rule.account_id)
            .bind(kind)
            .bind(folder)
            .bind(rule.deleted_remote_days.map(i64::from))
            .bind(i64::from(rule.enabled))
            .bind(&now)
            .bind(&now)
            .fetch_one(self.pool())
            .await
            .map_err(db_err)?;
            Ok(RetentionRule { id, ..rule.clone() })
        } else {
            sqlx::query(
                "UPDATE retention_rules SET account_id = ?, kind = ?, folder = ?, \
                 deleted_remote_days = ?, enabled = ?, updated_at = ? WHERE id = ?",
            )
            .bind(rule.account_id)
            .bind(kind)
            .bind(folder)
            .bind(rule.deleted_remote_days.map(i64::from))
            .bind(i64::from(rule.enabled))
            .bind(&now)
            .bind(rule.id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
            Ok(rule.clone())
        }
    }

    pub async fn delete_retention_rule(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM retention_rules WHERE id = ?")
            .bind(id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn retention_rule_crud() {
        let db = Database::open_memory().await.expect("db");
        let rule = RetentionRule {
            id: 0,
            account_id: None,
            kind: Some(DataKind::Mail),
            folder: Some("INBOX".into()),
            deleted_remote_days: Some(30),
            enabled: true,
        };
        let saved = db.save_retention_rule(&rule).await.expect("save");
        assert!(saved.id > 0);
        let rules = db.list_retention_rules().await.expect("list");
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].deleted_remote_days, Some(30));
        db.delete_retention_rule(saved.id).await.expect("delete");
        assert!(db.list_retention_rules().await.expect("list").is_empty());
    }
}
