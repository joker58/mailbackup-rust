use std::sync::Arc;

use mailbackup_core::{AccountId, CoreError, Result, RunStatus, VerifyReport};
use mailbackup_storage::VerifyService;
use uuid::Uuid;

use crate::events::{ServiceEvent, VerifyBusProgress};
use crate::service::AppService;

impl AppService {
    /// Starts an integrity check in the background and returns its id.
    pub async fn start_verify(
        self: &Arc<Self>,
        account_ids: Vec<AccountId>,
        include_files: bool,
    ) -> Result<String> {
        if account_ids.is_empty() {
            let accounts = self.db.list_accounts(false).await?;
            if accounts.is_empty() {
                return Err(CoreError::invalid("Нет ящиков для проверки"));
            }
        }
        let run_id = Uuid::new_v4().to_string();
        let service = self.clone();
        let id = run_id.clone();
        tokio::spawn(async move {
            let _ = service
                .run_verify_inner(id, account_ids, include_files)
                .await;
        });
        Ok(run_id)
    }

    /// Blocking variant used by the CLI.
    pub async fn run_verify_now(
        &self,
        account_ids: Vec<AccountId>,
        include_files: bool,
    ) -> Result<VerifyReport> {
        let run_id = Uuid::new_v4().to_string();
        self.run_verify_inner(run_id, account_ids, include_files)
            .await
    }

    async fn run_verify_inner(
        &self,
        run_id: String,
        account_ids: Vec<AccountId>,
        include_files: bool,
    ) -> Result<VerifyReport> {
        let settings = self.settings().await;
        let verifier = VerifyService::new(self.db.clone(), settings.archive_dir);
        let progress = VerifyBusProgress::arc(self.events.clone());
        let result = verifier
            .run(&run_id, &account_ids, include_files, Some(progress))
            .await;
        match result {
            Ok(report) => {
                self.events.publish(ServiceEvent::VerifyDone {
                    report: report.clone(),
                });
                Ok(report)
            }
            Err(error) => {
                tracing::error!(%error, "Проверка архива завершилась ошибкой");
                Err(error)
            }
        }
    }

    pub async fn verify_runs(&self, limit: i64) -> Result<Vec<VerifyReport>> {
        let settings = self.settings().await;
        VerifyService::new(self.db.clone(), settings.archive_dir)
            .list_runs(limit)
            .await
    }

    pub async fn verify_report(&self, run_id: &str) -> Result<VerifyReport> {
        let settings = self.settings().await;
        VerifyService::new(self.db.clone(), settings.archive_dir)
            .get_report(run_id)
            .await
    }

    pub async fn mark_for_redownload(&self, run_id: &str) -> Result<u64> {
        let settings = self.settings().await;
        VerifyService::new(self.db.clone(), settings.archive_dir)
            .mark_for_redownload(run_id)
            .await
    }

    pub async fn verify_active(&self) -> bool {
        // Verification is cheap to list; the UI can poll the latest run.
        let _ = RunStatus::Running;
        false
    }
}
