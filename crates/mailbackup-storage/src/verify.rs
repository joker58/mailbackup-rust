use std::sync::Arc;

use chrono::Utc;
use sqlx::Row;

use mailbackup_core::{
    AccountId, CoreError, DataKind, FindingStatus, ProgressEvent, ProgressPhase, ProgressSink,
    Result, VerifyFinding, VerifyReport,
};

use crate::atomic;
use crate::checksum::{verify_file, VerifyFile};
use crate::db::{db_err, parse_ts, ts, Database};

/// Re-reads archive files and compares SHA-256 with the value recorded during
/// download. Disk files are skipped by default (matching the original
/// MailBackup), but can be included explicitly.
pub struct VerifyService {
    db: Database,
    archive_root: std::path::PathBuf,
}

impl VerifyService {
    pub fn new(db: Database, archive_root: impl Into<std::path::PathBuf>) -> Self {
        Self {
            db,
            archive_root: archive_root.into(),
        }
    }

    pub async fn run(
        &self,
        run_id: &str,
        account_ids: &[AccountId],
        include_files: bool,
        progress: Option<Arc<dyn ProgressSink>>,
    ) -> Result<VerifyReport> {
        let accounts = if account_ids.is_empty() {
            self.db.list_accounts(false).await?
        } else {
            let mut result = Vec::new();
            for id in account_ids {
                if let Some(account) = self.db.get_account(*id).await? {
                    result.push(account);
                }
            }
            result
        };
        if accounts.is_empty() {
            return Err(CoreError::NotFound("Нет ящиков для проверки".into()));
        }

        sqlx::query(
            "INSERT INTO verify_runs (id, started_at, include_files, status) \
             VALUES (?, ?, ?, 'running')",
        )
        .bind(run_id)
        .bind(ts(Utc::now()))
        .bind(if include_files { 1_i64 } else { 0_i64 })
        .execute(self.db.pool())
        .await
        .map_err(db_err)?;

        let mut report = VerifyReport {
            id: run_id.to_string(),
            started_at: Utc::now(),
            finished_at: None,
            include_files,
            checked: 0,
            ok: 0,
            corrupt: 0,
            missing: 0,
            skipped: 0,
            findings: Vec::new(),
        };

        for account in &accounts {
            let account_dir = self.archive_root.join(account.account_dir());
            let items = self.db.list_items(account.id, None, false).await?;
            let total = items.len() as u64;
            let mut current = 0_u64;
            if let Some(sink) = &progress {
                sink.emit(
                    ProgressEvent::new(run_id, ProgressPhase::Verify)
                        .account(account.id, &account.email)
                        .progress(0, Some(total)),
                );
            }

            for item in items {
                current += 1;
                if item.status == mailbackup_core::ItemStatus::DeletedRemote {
                    continue;
                }
                if item.kind == DataKind::Files && !include_files {
                    report.skipped += 1;
                    continue;
                }
                report.checked += 1;
                let path = atomic::safe_join(&account_dir, &item.relative_path)?;
                // Cheap size check first: it catches truncation without reading
                // the whole file and satisfies the "presence + size" rule for
                // contacts and events.
                if let Ok(metadata) = tokio::fs::metadata(&path).await {
                    if metadata.is_file() && metadata.len() != item.size_bytes as u64 {
                        report.corrupt += 1;
                        self.db
                            .set_item_status_by_path(
                                account.id,
                                item.kind,
                                &item.relative_path,
                                mailbackup_core::ItemStatus::Corrupt,
                            )
                            .await?;
                        report.findings.push(
                            self.push_finding(
                                run_id,
                                account.id,
                                &account.email,
                                &item,
                                FindingStatus::Corrupt,
                                None,
                                &format!(
                                    "Размер не совпадает: ожидалось {}, фактически {}",
                                    item.size_bytes,
                                    metadata.len()
                                ),
                            )
                            .await?,
                        );
                        continue;
                    }
                }
                match verify_file(&path, &item.sha256).await? {
                    VerifyFile::Ok => {
                        report.ok += 1;
                        self.db
                            .set_item_status_by_path(
                                account.id,
                                item.kind,
                                &item.relative_path,
                                mailbackup_core::ItemStatus::Present,
                            )
                            .await?;
                        self.db
                            .mark_checksum_verified(account.id, item.kind, &item.relative_path)
                            .await?;
                    }
                    VerifyFile::Corrupt(actual) => {
                        report.corrupt += 1;
                        self.db
                            .set_item_status_by_path(
                                account.id,
                                item.kind,
                                &item.relative_path,
                                mailbackup_core::ItemStatus::Corrupt,
                            )
                            .await?;
                        report.findings.push(
                            self.push_finding(
                                run_id,
                                account.id,
                                &account.email,
                                &item,
                                FindingStatus::Corrupt,
                                Some(actual),
                                "SHA-256 не совпадает",
                            )
                            .await?,
                        );
                    }
                    VerifyFile::Missing => {
                        report.missing += 1;
                        self.db
                            .set_item_status_by_path(
                                account.id,
                                item.kind,
                                &item.relative_path,
                                mailbackup_core::ItemStatus::Missing,
                            )
                            .await?;
                        report.findings.push(
                            self.push_finding(
                                run_id,
                                account.id,
                                &account.email,
                                &item,
                                FindingStatus::Missing,
                                None,
                                "Файл отсутствует в архиве",
                            )
                            .await?,
                        );
                    }
                }
                if let Some(sink) = &progress {
                    if current % 25 == 0 || current == total {
                        sink.emit(
                            ProgressEvent::new(run_id, ProgressPhase::Verify)
                                .account(account.id, &account.email)
                                .kind(item.kind)
                                .progress(current, Some(total)),
                        );
                    }
                }
            }
        }

        report.finished_at = Some(Utc::now());
        let status = if report.corrupt > 0 || report.missing > 0 {
            "partial"
        } else {
            "success"
        };
        sqlx::query(
            "UPDATE verify_runs SET finished_at = ?, status = ?, checked = ?, ok = ?, \
             corrupt = ?, missing = ?, skipped = ? WHERE id = ?",
        )
        .bind(ts(Utc::now()))
        .bind(status)
        .bind(report.checked)
        .bind(report.ok)
        .bind(report.corrupt)
        .bind(report.missing)
        .bind(report.skipped)
        .bind(run_id)
        .execute(self.db.pool())
        .await
        .map_err(db_err)?;

        Ok(report)
    }

    async fn push_finding(
        &self,
        run_id: &str,
        account_id: AccountId,
        email: &str,
        item: &mailbackup_core::ArchiveItem,
        status: FindingStatus,
        actual: Option<String>,
        message: &str,
    ) -> Result<VerifyFinding> {
        let status_str = match status {
            FindingStatus::Ok => "ok",
            FindingStatus::Corrupt => "corrupt",
            FindingStatus::Missing => "missing",
            FindingStatus::Skipped => "skipped",
        };
        sqlx::query(
            "INSERT INTO verify_findings (verify_run_id, account_id, kind, relative_path, \
             expected_sha256, actual_sha256, status, message) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(run_id)
        .bind(account_id)
        .bind(item.kind.as_str())
        .bind(&item.relative_path)
        .bind(&item.sha256)
        .bind(&actual)
        .bind(status_str)
        .bind(message)
        .execute(self.db.pool())
        .await
        .map_err(db_err)?;
        Ok(VerifyFinding {
            account_id,
            email: email.to_string(),
            kind: item.kind,
            relative_path: item.relative_path.clone(),
            expected_sha256: item.sha256.clone(),
            actual_sha256: actual,
            status,
            message: Some(message.to_string()),
        })
    }

    pub async fn list_runs(&self, limit: i64) -> Result<Vec<VerifyReport>> {
        let rows = sqlx::query("SELECT * FROM verify_runs ORDER BY started_at DESC LIMIT ?")
            .bind(limit.clamp(1, 500))
            .fetch_all(self.db.pool())
            .await
            .map_err(db_err)?;
        Ok(rows.iter().map(report_from_row).collect())
    }

    pub async fn get_report(&self, run_id: &str) -> Result<VerifyReport> {
        let row = sqlx::query("SELECT * FROM verify_runs WHERE id = ?")
            .bind(run_id)
            .fetch_optional(self.db.pool())
            .await
            .map_err(db_err)?
            .ok_or_else(|| CoreError::NotFound(format!("Проверка {run_id}")))?;
        let mut report = report_from_row(&row);
        let rows = sqlx::query(
            "SELECT f.*, a.email FROM verify_findings f \
             LEFT JOIN accounts a ON a.id = f.account_id WHERE f.verify_run_id = ?",
        )
        .bind(run_id)
        .fetch_all(self.db.pool())
        .await
        .map_err(db_err)?;
        report.findings = rows
            .iter()
            .map(|row| {
                let status = match row.get::<String, _>("status").as_str() {
                    "corrupt" => FindingStatus::Corrupt,
                    "missing" => FindingStatus::Missing,
                    "skipped" => FindingStatus::Skipped,
                    _ => FindingStatus::Ok,
                };
                VerifyFinding {
                    account_id: row.get("account_id"),
                    email: row
                        .get::<Option<String>, _>("email")
                        .unwrap_or_else(|| "—".into()),
                    kind: DataKind::parse(&row.get::<String, _>("kind")).unwrap_or(DataKind::Mail),
                    relative_path: row.get("relative_path"),
                    expected_sha256: row.get("expected_sha256"),
                    actual_sha256: row.get("actual_sha256"),
                    status,
                    message: row.get("message"),
                }
            })
            .collect();
        Ok(report)
    }

    /// "Скачать заново": mark every corrupt/missing item for re-fetch by the
    /// next incremental backup.
    pub async fn mark_for_redownload(&self, run_id: &str) -> Result<u64> {
        let rows = sqlx::query(
            "SELECT account_id, kind, relative_path FROM verify_findings \
             WHERE verify_run_id = ? AND status IN ('corrupt', 'missing')",
        )
        .bind(run_id)
        .fetch_all(self.db.pool())
        .await
        .map_err(db_err)?;
        let mut count = 0_u64;
        for row in rows {
            let kind = DataKind::parse(&row.get::<String, _>("kind")).unwrap_or(DataKind::Mail);
            self.db
                .set_item_status_by_path(
                    row.get("account_id"),
                    kind,
                    &row.get::<String, _>("relative_path"),
                    mailbackup_core::ItemStatus::Missing,
                )
                .await?;
            count += 1;
        }
        sqlx::query("UPDATE verify_runs SET status = 'redownload' WHERE id = ?")
            .bind(run_id)
            .execute(self.db.pool())
            .await
            .map_err(db_err)?;
        Ok(count)
    }
}

fn report_from_row(row: &sqlx::sqlite::SqliteRow) -> VerifyReport {
    VerifyReport {
        id: row.get("id"),
        started_at: parse_ts(&row.get::<String, _>("started_at")),
        finished_at: row
            .get::<Option<String>, _>("finished_at")
            .as_deref()
            .map(parse_ts),
        include_files: row.get::<i64, _>("include_files") != 0,
        checked: row.get("checked"),
        ok: row.get("ok"),
        corrupt: row.get("corrupt"),
        missing: row.get("missing"),
        skipped: row.get("skipped"),
        findings: Vec::new(),
    }
}
