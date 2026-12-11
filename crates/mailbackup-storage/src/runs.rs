use chrono::Utc;
use sqlx::Row;

use mailbackup_core::{
    Account, AccountId, BackupRun, CoreError, Result, RunAccount, RunDetails, RunStats, RunStatus,
    RunTrigger,
};

use crate::db::{db_err, parse_ts, ts, Database};

fn stats_from(value: Option<String>) -> Option<RunStats> {
    value.and_then(|json| serde_json::from_str(&json).ok())
}

fn stats_json(stats: Option<&RunStats>) -> Option<String> {
    stats.and_then(|stats| serde_json::to_string(stats).ok())
}

fn run_from_row(row: &sqlx::sqlite::SqliteRow) -> BackupRun {
    BackupRun {
        id: row.get("id"),
        trigger: RunTrigger::parse(&row.get::<String, _>("trigger")),
        status: RunStatus::parse(&row.get::<String, _>("status")),
        started_at: parse_ts(&row.get::<String, _>("started_at")),
        finished_at: row
            .get::<Option<String>, _>("finished_at")
            .as_deref()
            .map(parse_ts),
        accounts_total: row.get("accounts_total"),
        accounts_done: row.get("accounts_done"),
        accounts_failed: row.get("accounts_failed"),
        error: row.get("error"),
        stats: stats_from(row.get("stats_json")),
    }
}

fn run_account_from_row(row: &sqlx::sqlite::SqliteRow) -> RunAccount {
    RunAccount {
        run_id: row.get("run_id"),
        account_id: row.get("account_id"),
        email: row.get("email"),
        status: RunStatus::parse(&row.get::<String, _>("status")),
        started_at: row
            .get::<Option<String>, _>("started_at")
            .as_deref()
            .map(parse_ts),
        finished_at: row
            .get::<Option<String>, _>("finished_at")
            .as_deref()
            .map(parse_ts),
        error: row.get("error"),
        stats: stats_from(row.get("stats_json")),
    }
}

impl Database {
    pub async fn create_backup_run(
        &self,
        id: &str,
        trigger: RunTrigger,
        accounts: &[Account],
    ) -> Result<()> {
        let now = ts(Utc::now());
        let mut tx = self.pool().begin().await.map_err(db_err)?;
        sqlx::query(
            "INSERT INTO backup_runs (id, trigger, status, started_at, accounts_total) \
             VALUES (?, ?, 'running', ?, ?)",
        )
        .bind(id)
        .bind(trigger.as_str())
        .bind(&now)
        .bind(accounts.len() as i64)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        for account in accounts {
            sqlx::query(
                "INSERT INTO run_accounts (run_id, account_id, email, status) \
                 VALUES (?, ?, ?, 'running')",
            )
            .bind(id)
            .bind(account.id)
            .bind(&account.email)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }

    pub async fn start_run_account(&self, run_id: &str, account_id: AccountId) -> Result<()> {
        sqlx::query(
            "UPDATE run_accounts SET status = 'running', started_at = ? \
             WHERE run_id = ? AND account_id = ?",
        )
        .bind(ts(Utc::now()))
        .bind(run_id)
        .bind(account_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn finish_run_account(
        &self,
        run_id: &str,
        account_id: AccountId,
        status: RunStatus,
        stats: Option<&RunStats>,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE run_accounts SET status = ?, finished_at = ?, stats_json = ?, error = ? \
             WHERE run_id = ? AND account_id = ?",
        )
        .bind(status.as_str())
        .bind(ts(Utc::now()))
        .bind(stats_json(stats))
        .bind(error)
        .bind(run_id)
        .bind(account_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        self.refresh_run_counts(run_id).await
    }

    async fn refresh_run_counts(&self, run_id: &str) -> Result<()> {
        sqlx::query(
            "UPDATE backup_runs SET \
                accounts_total = (SELECT COUNT(*) FROM run_accounts WHERE run_id = ?), \
                accounts_done = (SELECT COUNT(*) FROM run_accounts WHERE run_id = ? \
                                 AND status IN ('success', 'partial')), \
                accounts_failed = (SELECT COUNT(*) FROM run_accounts WHERE run_id = ? \
                                   AND status IN ('failed', 'cancelled')) \
             WHERE id = ?",
        )
        .bind(run_id)
        .bind(run_id)
        .bind(run_id)
        .bind(run_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn finish_backup_run(
        &self,
        run_id: &str,
        status: RunStatus,
        stats: Option<&RunStats>,
        error: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE backup_runs SET status = ?, finished_at = ?, stats_json = ?, error = ? \
             WHERE id = ?",
        )
        .bind(status.as_str())
        .bind(ts(Utc::now()))
        .bind(stats_json(stats))
        .bind(error)
        .bind(run_id)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        self.refresh_run_counts(run_id).await
    }

    pub async fn get_run(&self, id: &str) -> Result<Option<BackupRun>> {
        let row = sqlx::query("SELECT * FROM backup_runs WHERE id = ?")
            .bind(id)
            .fetch_optional(self.pool())
            .await
            .map_err(db_err)?;
        Ok(row.as_ref().map(run_from_row))
    }

    pub async fn list_runs(&self, limit: i64) -> Result<Vec<BackupRun>> {
        let rows = sqlx::query("SELECT * FROM backup_runs ORDER BY started_at DESC LIMIT ?")
            .bind(limit.clamp(1, 1000))
            .fetch_all(self.pool())
            .await
            .map_err(db_err)?;
        Ok(rows.iter().map(run_from_row).collect())
    }

    pub async fn run_accounts(&self, run_id: &str) -> Result<Vec<RunAccount>> {
        let rows = sqlx::query(
            "SELECT * FROM run_accounts WHERE run_id = ? ORDER BY email COLLATE NOCASE",
        )
        .bind(run_id)
        .fetch_all(self.pool())
        .await
        .map_err(db_err)?;
        Ok(rows.iter().map(run_account_from_row).collect())
    }

    pub async fn run_details(&self, run_id: &str) -> Result<RunDetails> {
        let run = self
            .get_run(run_id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("Запуск {run_id}")))?;
        let accounts = self.run_accounts(run_id).await?;
        Ok(RunDetails { run, accounts })
    }

    pub async fn last_run_account(&self, account_id: AccountId) -> Result<Option<RunAccount>> {
        let row = sqlx::query(
            "SELECT ra.* FROM run_accounts ra \
             JOIN backup_runs br ON br.id = ra.run_id \
             WHERE ra.account_id = ? ORDER BY br.started_at DESC LIMIT 1",
        )
        .bind(account_id)
        .fetch_optional(self.pool())
        .await
        .map_err(db_err)?;
        Ok(row.as_ref().map(run_account_from_row))
    }

    /// Marks runs that were interrupted by a crash/reboot as failed. Called
    /// once at startup; WAL guarantees that already committed items survive.
    pub async fn recover_interrupted_runs(&self) -> Result<u64> {
        let now = ts(Utc::now());
        let result = sqlx::query(
            "UPDATE backup_runs SET status = 'failed', finished_at = ?, \
             error = COALESCE(error, 'Приложение было закрыто во время резервного копирования') \
             WHERE status = 'running'",
        )
        .bind(&now)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        sqlx::query(
            "UPDATE run_accounts SET status = 'failed', finished_at = ?, \
             error = COALESCE(error, 'Запуск прерван') WHERE status = 'running'",
        )
        .bind(&now)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        // Never leave a green "running" spinner forever after a crash.
        sqlx::query(
            "UPDATE kind_status SET state = 'error', \
             last_error = COALESCE(last_error, 'Запуск был прерван'), updated_at = ? \
             WHERE state = 'running'",
        )
        .bind(&now)
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use mailbackup_core::{Account, AccountDraft, FilesMode, Provider};

    fn account(email: &str) -> Account {
        let provider = Provider::detect(email);
        Account {
            id: 1,
            email: email.into(),
            display_name: None,
            provider,
            enabled: true,
            imap: provider.default_imap(),
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn run_lifecycle_and_recovery() {
        let db = Database::open_memory().await.expect("db");
        let account = db
            .save_account(&AccountDraft {
                email: "a@example.org".into(),
                display_name: None,
                provider: Some(Provider::Generic),
                enabled: true,
                imap: Provider::Generic.default_imap(),
                webdav: Provider::Generic.default_webdav(),
                files_mode: FilesMode::WebDav,
                caldav: Provider::Generic.default_caldav(),
                carddav: Provider::Generic.default_carddav(),
                secrets: Default::default(),
            })
            .await
            .expect("account");

        db.create_backup_run("run-1", RunTrigger::Manual, std::slice::from_ref(&account))
            .await
            .expect("run");
        db.start_run_account("run-1", account.id)
            .await
            .expect("start");
        db.finish_run_account(
            "run-1",
            account.id,
            RunStatus::Success,
            Some(&RunStats {
                mail_items: 3,
                ..Default::default()
            }),
            None,
        )
        .await
        .expect("finish account");
        db.finish_backup_run("run-1", RunStatus::Success, None, None)
            .await
            .expect("finish run");

        let details = db.run_details("run-1").await.expect("details");
        assert_eq!(details.accounts.len(), 1);
        assert_eq!(details.run.accounts_done, 1);
        assert_eq!(
            details.accounts[0]
                .stats
                .as_ref()
                .map(|stats| stats.mail_items),
            Some(3)
        );

        db.create_backup_run("run-2", RunTrigger::Schedule, &[account.clone()])
            .await
            .expect("run 2");
        db.set_kind_status(
            account.id,
            mailbackup_core::DataKind::Mail,
            mailbackup_core::KindState::Running,
            None,
            None,
            Some("run-2"),
        )
        .await
        .expect("kind running");
        let recovered = db.recover_interrupted_runs().await.expect("recover");
        assert_eq!(recovered, 1);
        assert_eq!(
            db.get_run("run-2")
                .await
                .expect("get")
                .map(|run| run.status),
            Some(RunStatus::Failed)
        );
        let statuses = db.kind_statuses(account.id).await.expect("statuses");
        assert!(statuses.iter().any(|status| {
            status.kind == mailbackup_core::DataKind::Mail
                && status.state == mailbackup_core::KindState::Error
        }));
    }

    #[test]
    fn account_helper_compiles() {
        let _ = account("x@yandex.ru");
    }
}
