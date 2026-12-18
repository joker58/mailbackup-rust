use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use mailbackup_core::{
    Account, CoreError, DataKind, ImapAuth, Provider, RestoreJob, RestoreOutcome, RestoreRequest,
    RestoreTarget, Result, RunStatus, SecretString,
};
use mailbackup_protocols::{
    CalDavRestoreTarget, CardDavRestoreTarget, ImapRestoreTarget, WebDavRestoreTarget,
    YandexDiskRestoreTarget,
};
use mailbackup_storage::{new_restore_job, ArchiveStore};

use crate::csv;
use crate::events::ServiceEvent;
use crate::service::{AppService, RestoreState};

impl AppService {
    /// Starts (or resumes) a restore job. Returns immediately; subscribe to
    /// `ServiceEvent::RestoreProgress` / `RestoreDone` for live updates.
    pub async fn start_restore(self: &Arc<Self>, request: RestoreRequest) -> Result<String> {
        let source = self
            .db
            .get_account(request.source_account_id)
            .await?
            .ok_or_else(|| CoreError::not_found("Ящик-источник не найден"))?;
        let settings = self.settings().await;
        let target_email = if request.target_email.trim().is_empty() {
            source.email.clone()
        } else {
            request.target_email.trim().to_string()
        };
        let target_provider = request.target_provider.unwrap_or(source.provider);
        let kinds = if request.kinds.is_empty() {
            DataKind::ALL.to_vec()
        } else {
            request.kinds.clone()
        };

        let targets = self
            .build_restore_targets(&source, &request, &target_email, target_provider, &kinds)
            .await?;
        if targets.is_empty() {
            return Err(CoreError::invalid(
                "Не задан ни один целевой сервер для восстановления",
            ));
        }

        let archive = ArchiveStore::new(
            self.db.clone(),
            settings.archive_dir.clone(),
            source.clone(),
        )
        .with_encryption_key(self.archive_key().await?);
        let mut items = archive
            .items(request.snapshot_id.as_deref(), &kinds)
            .await?;
        if !request.remote_ids.is_empty() {
            let selected: HashSet<String> = request.remote_ids.iter().cloned().collect();
            items.retain(|item| selected.contains(&item.remote_id));
        }
        if items.is_empty() {
            return Err(CoreError::invalid(
                "В выбранном снимке/архиве нет подходящих объектов для восстановления",
            ));
        }
        // If the archive is mirrored to S3, materialize missing files before
        // the background restore starts reading them from the local cache.
        for item in &items {
            if let Err(error) = self.s3_ensure_local(source.id, &item.relative_path).await {
                tracing::warn!(path = %item.relative_path, %error, "Не удалось получить файл из S3");
            }
        }

        let target_json = serde_json::json!({
            "email": target_email,
            "provider": target_provider,
            "imap": &request.target_imap,
            "webdav": &request.target_webdav,
            "caldav": &request.target_caldav,
            "carddav": &request.target_carddav,
        })
        .to_string();
        let snapshot = request.snapshot_id.clone();
        // A selective restore must never resume a whole-account job: its item
        // set and progress are different.
        let job = if !request.remote_ids.is_empty() {
            let job = new_restore_job(source.id, snapshot.clone(), &target_email);
            self.db.create_restore_job(&job, &target_json).await?;
            job
        } else {
            match self
                .db
                .find_resumable_restore(source.id, snapshot.as_deref(), &target_email)
                .await?
            {
                Some(existing) => {
                    self.db.restart_restore_job(&existing.id).await?;
                    existing
                }
                None => {
                    let job = new_restore_job(source.id, snapshot.clone(), &target_email);
                    self.db.create_restore_job(&job, &target_json).await?;
                    job
                }
            }
        };

        self.db
            .set_restore_job_total(&job.id, items.len() as i64)
            .await?;

        let token = CancellationToken::new();
        self.active_restores.lock().await.insert(
            job.id.clone(),
            RestoreState {
                token: token.clone(),
            },
        );
        let service = self.clone();
        let job_id = job.id.clone();
        let run_items = items.clone();
        tokio::spawn(async move {
            service
                .run_restore(job_id, archive, run_items, targets, token)
                .await;
        });
        Ok(job.id)
    }

    async fn build_restore_targets(
        &self,
        source: &Account,
        request: &RestoreRequest,
        target_email: &str,
        provider: Provider,
        kinds: &[DataKind],
    ) -> Result<HashMap<DataKind, Arc<dyn RestoreTarget>>> {
        let mut target = source.clone();
        target.id = 0;
        target.email = target_email.to_string();
        target.provider = provider;
        target.imap = request
            .target_imap
            .clone()
            .unwrap_or_else(|| source.imap.clone());
        target.webdav = request
            .target_webdav
            .clone()
            .unwrap_or_else(|| source.webdav.clone());
        target.caldav = request
            .target_caldav
            .clone()
            .unwrap_or_else(|| source.caldav.clone());
        target.carddav = request
            .target_carddav
            .clone()
            .unwrap_or_else(|| source.carddav.clone());

        let mut targets: HashMap<DataKind, Arc<dyn RestoreTarget>> = HashMap::new();
        for kind in kinds {
            let secret = match request.secrets.for_kind(*kind) {
                Some(value) => Some(value.to_string()),
                None if target_email.eq_ignore_ascii_case(&source.email) => self
                    .secret(source.id, kind.secret_kind())
                    .await?
                    .map(|secret| secret.expose().to_string()),
                None => None,
            };
            let Some(secret) = secret else {
                tracing::warn!(kind = kind.as_str(), "Пароль для восстановления не задан");
                continue;
            };
            let mut secret = SecretString::new(secret);
            if *kind == DataKind::Mail && target.imap.auth == ImapAuth::OAuth2 {
                secret = self.oauth_mail_credential(secret.expose()).await?;
            }
            let target_impl: Option<Arc<dyn RestoreTarget>> = match kind {
                DataKind::Mail if target.imap.is_configured() => {
                    Some(Arc::new(ImapRestoreTarget::new(&target, secret)))
                }
                DataKind::Files if target.files_mode == mailbackup_core::FilesMode::YandexRest => {
                    Some(Arc::new(YandexDiskRestoreTarget::new(secret)?))
                }
                DataKind::Files if target.webdav.is_configured() => {
                    Some(Arc::new(WebDavRestoreTarget::new(
                        &target.webdav.url,
                        target.webdav_username(),
                        secret,
                        provider,
                    )?))
                }
                DataKind::Contacts if target.carddav.is_configured() => Some(Arc::new(
                    CardDavRestoreTarget::for_account(DataKind::Contacts, &target, secret)?,
                )),
                DataKind::Calendar if target.caldav.is_configured() => Some(Arc::new(
                    CalDavRestoreTarget::for_account(DataKind::Calendar, &target, secret)?,
                )),
                _ => None,
            };
            if let Some(target_impl) = target_impl {
                targets.insert(*kind, target_impl);
            }
        }
        Ok(targets)
    }

    async fn run_restore(
        self: Arc<Self>,
        job_id: String,
        archive: ArchiveStore,
        items: Vec<mailbackup_core::RestoreItem>,
        targets: HashMap<DataKind, Arc<dyn RestoreTarget>>,
        token: CancellationToken,
    ) {
        let total = items.len() as i64;
        let _ = self.db.set_restore_job_total(&job_id, total).await;
        let statuses = self
            .db
            .restore_item_statuses(&job_id)
            .await
            .unwrap_or_default();
        let mut done = 0_i64;
        let mut failed = 0_i64;
        let mut current = 0_u64;
        let mut last_error: Option<String> = None;

        for item in items {
            if token.is_cancelled() {
                break;
            }
            current += 1;
            if let Some(status) = statuses.get(&(item.kind, item.remote_id.clone())) {
                if status == "done" || status == "skipped" {
                    done += 1;
                    continue;
                }
            }
            let Some(target) = targets.get(&item.kind) else {
                failed += 1;
                let message = format!("Нет целевого сервера для {}", item.kind.as_str());
                last_error = Some(message.clone());
                let _ = self
                    .db
                    .set_restore_item(
                        &job_id,
                        item.account_id,
                        item.kind,
                        &item.remote_id,
                        "error",
                        Some(&message),
                    )
                    .await;
                continue;
            };
            let result: Result<RestoreOutcome> = async {
                target.ensure_scope(&item.scope).await?;
                let data = archive.read_item(&item).await?;
                target.put(&item, &data).await
            }
            .await;
            match result {
                Ok(_) => {
                    done += 1;
                    let _ = self
                        .db
                        .set_restore_item(
                            &job_id,
                            item.account_id,
                            item.kind,
                            &item.remote_id,
                            "done",
                            None,
                        )
                        .await;
                }
                Err(error) => {
                    failed += 1;
                    last_error = Some(error.to_string());
                    let _ = self
                        .db
                        .set_restore_item(
                            &job_id,
                            item.account_id,
                            item.kind,
                            &item.remote_id,
                            "error",
                            Some(&error.to_string()),
                        )
                        .await;
                }
            }
            if current % 10 == 0 {
                let _ = self
                    .db
                    .update_restore_progress(&job_id, total, done, failed)
                    .await;
                self.events.publish(ServiceEvent::RestoreProgress {
                    job_id: job_id.clone(),
                    current,
                    total: total as u64,
                    message: Some(item.relative_path.clone()),
                });
            }
        }

        let status = if token.is_cancelled() {
            RunStatus::Cancelled
        } else if failed == 0 {
            RunStatus::Success
        } else if done > 0 {
            RunStatus::Partial
        } else {
            RunStatus::Failed
        };
        let _ = self
            .db
            .update_restore_progress(&job_id, total, done, failed)
            .await;
        let _ = self
            .db
            .finish_restore_job(&job_id, status, last_error.as_deref())
            .await;
        self.active_restores.lock().await.remove(&job_id);
        self.events.publish(ServiceEvent::RestoreDone {
            job_id,
            status,
            done,
            failed,
            error: last_error,
        });
    }

    pub async fn stop_restore(&self, job_id: &str) -> Result<bool> {
        let active = self.active_restores.lock().await;
        if let Some(state) = active.get(job_id) {
            state.token.cancel();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub async fn restore_jobs(&self, limit: i64) -> Result<Vec<RestoreJob>> {
        self.db.list_restore_jobs(limit).await
    }

    pub async fn restore_job(&self, job_id: &str) -> Result<Option<RestoreJob>> {
        self.db.get_restore_job(job_id).await
    }

    /// Batch restore from `source_email;target_email;mail_pw;files_pw;contacts_pw;calendar_pw`.
    pub async fn start_restore_batch(self: &Arc<Self>, content: &str) -> Result<Vec<String>> {
        let rows = csv::parse_restore_rows(content)?;
        if rows.is_empty() {
            return Err(CoreError::invalid("Файл не содержит строк восстановления"));
        }
        let mut jobs = Vec::new();
        for row in rows {
            let source = self
                .db
                .account_by_email(&row.source_email)
                .await?
                .ok_or_else(|| {
                    CoreError::not_found(format!(
                        "Ящик-источник {} не найден в списке",
                        row.source_email
                    ))
                })?;
            let request = RestoreRequest {
                source_account_id: source.id,
                snapshot_id: None,
                remote_ids: Vec::new(),
                target_email: row.target_email,
                target_provider: Some(source.provider),
                target_imap: Some(source.imap.clone()),
                target_webdav: Some(source.webdav.clone()),
                target_caldav: Some(source.caldav.clone()),
                target_carddav: Some(source.carddav.clone()),
                kinds: Vec::new(),
                secrets: mailbackup_core::SecretInput {
                    mail: row.mail_password,
                    files: row.files_password,
                    contacts: row.contacts_password,
                    calendar: row.calendar_password,
                },
            };
            jobs.push(self.start_restore(request).await?);
        }
        Ok(jobs)
    }

    /// Used by tests and CLI polling.
    pub async fn restore_status(&self, job_id: &str) -> Result<Option<RunStatus>> {
        Ok(self.db.get_restore_job(job_id).await?.map(|job| job.status))
    }
}
