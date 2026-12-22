use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use tokio::sync::{Mutex, RwLock, Semaphore};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use mailbackup_core::{
    next_occurrence, Account, AccountDraft, AccountId, AccountStatus, AccountView, AppInfo,
    BackupSink, BackupSource, CoreError, DataKind, ImapAuth, ItemStatus, KindState, Provider,
    Result, RetentionRule, RunDetails, RunStats, RunStatus, RunTrigger, ScheduleSpec, SecretInput,
    SecretKey, SecretKind, SecretPresence, SecretString, Settings, Snapshot, SyncContext,
    TestResult, TlsMode,
};
use mailbackup_crypto::{open_secret_store_with_service, KEYRING_SERVICE};
use mailbackup_protocols::{
    CalDavSource, CardDavSource, ImapSource, WebDavSource, YandexDiskRestSource,
};
use mailbackup_storage::{
    account_root, write_account_checksums, ArchiveSink, Database, DbSyncState, SnapshotService,
};

use crate::csv::{self, ImportReport};
use crate::events::{ActiveRun, BusProgress, EventBus, ServiceEvent};
use crate::notify::SmtpNotifier;
use crate::os_schedule;
use crate::paths::AppPaths;
use crate::run_lock::RunLock;
use crate::run_report::{render_run_report, RunReport};

struct ActiveRunState {
    trigger: RunTrigger,
    started_at: DateTime<Utc>,
    account_ids: Vec<AccountId>,
    emails: Vec<String>,
    token: CancellationToken,
    _lock: Option<RunLock>,
}

pub(crate) struct RestoreState {
    pub(crate) token: CancellationToken,
}
pub struct AppService {
    pub paths: AppPaths,
    pub db: Database,
    pub secrets: Arc<dyn mailbackup_core::SecretStore>,
    pub events: EventBus,
    pub(crate) settings: RwLock<Settings>,
    active_runs: Mutex<HashMap<String, ActiveRunState>>,
    pub(crate) active_restores: Mutex<HashMap<String, RestoreState>>,
    scheduler: Mutex<Option<JoinHandle<()>>>,
    next_run: RwLock<Option<DateTime<Utc>>>,
}

fn best_retention_rule<'a>(
    rules: &'a [RetentionRule],
    account_id: AccountId,
    kind: DataKind,
    folder: &str,
) -> Option<&'a RetentionRule> {
    rules
        .iter()
        .filter(|rule| {
            rule.enabled
                && rule.account_id.is_none_or(|id| id == account_id)
                && rule.kind.is_none_or(|value| value == kind)
                && rule.folder.as_deref().is_none_or(|value| value == folder)
        })
        .max_by_key(|rule| {
            let mut score = 0_i32;
            if rule.account_id.is_some() {
                score += 4;
            }
            if rule.kind.is_some() {
                score += 2;
            }
            if rule.folder.is_some() {
                score += 2;
            }
            (score, rule.id)
        })
}

impl AppService {
    pub async fn open(paths: AppPaths) -> Result<Arc<Self>> {
        Self::open_with_backend(paths, None).await
    }

    /// `backend = None` means "use the value from settings (Auto by default)".
    pub async fn open_with_backend(
        paths: AppPaths,
        backend: Option<mailbackup_core::SecretsBackend>,
    ) -> Result<Arc<Self>> {
        paths.ensure()?;
        let db = Database::open(&paths.db_path).await?;
        let recovered = db.recover_interrupted_runs().await?;
        let normalized = db.normalize_provider_endpoints().await?;
        if normalized > 0 {
            tracing::info!(accounts = normalized, "Провайдерские DAV-адреса обновлены");
        }
        if recovered > 0 {
            tracing::warn!(recovered, "Прерванные запуски помечены как failed");
        }
        let stored = db.load_settings().await?;
        let mut settings = stored.clone().unwrap_or_default();
        if settings.archive_dir.as_os_str().is_empty() {
            settings.archive_dir = paths.default_archive_dir.clone();
        }
        if settings.max_parallel_accounts == 0 {
            settings.max_parallel_accounts = 2;
        }
        std::fs::create_dir_all(&settings.archive_dir)?;
        if stored.is_none() {
            db.save_settings(&settings).await?;
        }
        let backend = backend.unwrap_or(settings.secrets_backend);
        let keyring_service = keyring_service_for(&paths.data_dir);
        let secrets =
            open_secret_store_with_service(&paths.data_dir, backend, &keyring_service).await?;
        tracing::info!(
            archive = %settings.archive_dir.display(),
            data_dir = %paths.data_dir.display(),
            secret_backend = secrets.backend_name(),
            "app service initialized"
        );
        let service = Arc::new(Self {
            paths,
            db,
            secrets,
            events: EventBus::default(),
            settings: RwLock::new(settings),
            active_runs: Mutex::new(HashMap::new()),
            active_restores: Mutex::new(HashMap::new()),
            scheduler: Mutex::new(None),
            next_run: RwLock::new(None),
        });
        service.migrate_equivalent_custom_oauth_client().await?;
        Ok(service)
    }

    pub fn progress_sink(&self) -> Arc<dyn mailbackup_core::ProgressSink> {
        BusProgress::arc(self.events.clone())
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<ServiceEvent> {
        self.events.subscribe()
    }

    pub async fn settings(&self) -> Settings {
        self.settings.read().await.clone()
    }

    /// Re-read persisted settings so a long-running service picks up schedule
    /// changes made by the GUI without requiring a service restart.
    pub async fn reload_settings(&self) -> Result<Settings> {
        let stored = self.db.load_settings().await?;
        let mut settings = stored.unwrap_or_default();
        if settings.archive_dir.as_os_str().is_empty() {
            settings.archive_dir = self.paths.default_archive_dir.clone();
        }
        if settings.max_parallel_accounts == 0 {
            settings.max_parallel_accounts = 2;
        }
        *self.settings.write().await = settings.clone();
        Ok(settings)
    }

    pub async fn save_settings(self: &Arc<Self>, mut settings: Settings) -> Result<Settings> {
        if settings.archive_dir.as_os_str().is_empty() {
            settings.archive_dir = self.paths.default_archive_dir.clone();
        }
        settings.max_parallel_accounts = settings.max_parallel_accounts.clamp(1, 4);
        std::fs::create_dir_all(&settings.archive_dir)?;
        if settings.smtp.enabled && settings.smtp.port == 0 {
            return Err(CoreError::invalid("Укажите порт SMTP"));
        }
        if settings.encrypt_archive {
            self.ensure_archive_key().await?;
        }
        self.db.save_settings(&settings).await?;
        self.db.save_schedule(&settings.schedule).await?;
        *self.settings.write().await = settings.clone();
        let scheduler_running = self.scheduler.lock().await.is_some();
        if scheduler_running {
            self.clone().restart_scheduler().await;
        }
        Ok(settings)
    }

    pub async fn list_retention_rules(&self) -> Result<Vec<RetentionRule>> {
        self.db.list_retention_rules().await
    }
    pub async fn save_retention_rule(&self, rule: RetentionRule) -> Result<RetentionRule> {
        self.db.save_retention_rule(&rule).await
    }

    pub async fn delete_retention_rule(&self, id: i64) -> Result<()> {
        self.db.delete_retention_rule(id).await
    }

    pub async fn s3_mirror(&self) -> Result<Option<crate::s3::S3Mirror>> {
        let settings = self.settings().await;
        if !settings.s3.enabled {
            return Ok(None);
        }
        let secret = self
            .secret(0, SecretKind::S3)
            .await?
            .map(|secret| secret.expose().to_string())
            .unwrap_or_default();
        crate::s3::mirror_from_settings(&settings, &secret)
    }

    pub async fn sync_s3(&self) -> Result<Option<(u64, u64)>> {
        let settings = self.settings().await;
        let Some(mirror) = self.s3_mirror().await? else {
            return Ok(None);
        };
        let result = mirror.upload_archive(&settings.archive_dir).await?;
        tracing::info!(files = result.0, bytes = result.1, "S3 mirror uploaded");
        Ok(Some(result))
    }

    pub async fn s3_ensure_local(&self, account_id: AccountId, relative: &str) -> Result<bool> {
        let Some(mirror) = self.s3_mirror().await? else {
            return Ok(false);
        };
        let account = self
            .db
            .get_account(account_id)
            .await?
            .ok_or_else(|| CoreError::not_found(format!("Ящик #{account_id}")))?;
        let settings = self.settings().await;
        let root = mailbackup_storage::account_root(&settings.archive_dir, &account);
        mirror.ensure_local(&root, relative).await
    }

    pub async fn app_info(&self) -> AppInfo {
        let settings = self.settings().await;
        let portable = std::env::current_exe()
            .map(|path| {
                let path = path.to_string_lossy().replace('\\', "/");
                path.contains("/target/debug/") || path.contains("/target/release/")
            })
            .unwrap_or(false);
        AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            data_dir: self.paths.data_dir.clone(),
            archive_dir: settings.archive_dir,
            os: std::env::consts::OS.to_string(),
            secret_backend: self.secrets.backend_name().to_string(),
            portable,
            system_locale: sys_locale::get_locale().unwrap_or_else(|| "en".into()),
        }
    }

    // ------------------------------------------------------------------
    // Accounts
    // ------------------------------------------------------------------

    pub async fn list_accounts(&self) -> Result<Vec<AccountView>> {
        let accounts = self.db.list_accounts(false).await?;
        let mut views = Vec::with_capacity(accounts.len());
        for account in accounts {
            views.push(self.account_view(account).await?);
        }
        Ok(views)
    }

    pub async fn account(&self, id: AccountId) -> Result<AccountView> {
        let account = self
            .db
            .get_account(id)
            .await?
            .ok_or_else(|| CoreError::not_found(format!("Ящик #{id}")))?;
        self.account_view(account).await
    }

    async fn account_view(&self, account: Account) -> Result<AccountView> {
        let stored_presence = self.db.secret_presence(account.id).await?;
        let mut presence = SecretPresence::default();
        for kind in DataKind::ALL {
            let secret_kind = kind.secret_kind();
            let key = SecretKey::new(account.id, secret_kind);
            match self.secrets.contains(&key).await {
                Ok(true) => presence.set(kind, true),
                Ok(false) => {
                    // The metadata database may still contain a stale
                    // `secret_refs` row after a keychain reset, profile change
                    // or uninstall. Do not show a password that cannot be read.
                    if stored_presence.has(kind) {
                        self.db.clear_secret_ref(account.id, secret_kind).await.ok();
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "Не удалось проверить наличие секрета");
                    presence.set(kind, stored_presence.has(kind));
                }
            }
        }
        let statuses = self.db.kind_statuses(account.id).await?;
        let mut map: HashMap<DataKind, AccountStatus> = statuses
            .into_iter()
            .map(|status| (status.kind, status))
            .collect();
        let mut result = Vec::with_capacity(4);
        for kind in DataKind::ALL {
            let server_configured = kind_configured(&account, kind);
            let stored = map.remove(&kind);
            let status = if !server_configured {
                AccountStatus::not_configured(kind)
            } else if let Some(status) = stored {
                if !presence.has(kind) && status.state != KindState::NotConfigured {
                    AccountStatus {
                        kind,
                        state: KindState::Error,
                        last_error: Some(
                            "Пароль приложения не задан или недоступен. Введите его в разделе «Ящики»."
                                .into(),
                        ),
                        last_success_at: status.last_success_at,
                        last_run_id: status.last_run_id,
                    }
                } else {
                    status
                }
            } else if presence.has(kind) {
                AccountStatus::never(kind)
            } else {
                AccountStatus::not_configured(kind)
            };
            result.push(status);
        }
        result.sort_by_key(|status| status.kind);
        let last_backup_at = result
            .iter()
            .filter_map(|status| status.last_success_at)
            .max();
        let (mail_count, mail_bytes) = self.db.mail_stats(account.id).await?;
        Ok(AccountView {
            account,
            secrets: presence,
            statuses: result,
            mail: mailbackup_core::MailStats {
                count: mail_count,
                bytes: mail_bytes,
                last_backup_at,
            },
        })
    }

    pub async fn save_account(self: &Arc<Self>, draft: AccountDraft) -> Result<AccountView> {
        if draft.email.trim().is_empty() || !draft.email.contains('@') {
            return Err(CoreError::invalid("Укажите адрес электронной почты"));
        }
        let account = self.db.save_account(&draft).await?;
        self.apply_secret_input(account.id, &draft.secrets).await?;
        self.account_view(account).await
    }

    async fn apply_secret_input(&self, account_id: AccountId, input: &SecretInput) -> Result<()> {
        for kind in DataKind::ALL {
            if let Some(value) = input.for_kind(kind) {
                self.store_secret(account_id, kind.secret_kind(), value)
                    .await?;
            }
        }
        Ok(())
    }

    async fn store_secret(
        &self,
        account_id: AccountId,
        kind: SecretKind,
        value: &str,
    ) -> Result<()> {
        let key = SecretKey::new(account_id, kind);
        self.secrets
            .set(&key, &SecretString::new(value.to_string()))
            .await?;
        self.db
            .set_secret_ref(account_id, kind, self.secrets.backend_name())
            .await?;
        Ok(())
    }

    pub async fn set_secret(
        &self,
        account_id: AccountId,
        kind: SecretKind,
        value: Option<String>,
    ) -> Result<SecretPresence> {
        // SMTP credentials and global archive/S3 keys have no account row.
        if account_id == 0
            && matches!(
                kind,
                SecretKind::Smtp | SecretKind::Archive | SecretKind::S3
            )
        {
            let key = SecretKey::new(0, kind);
            match value.map(|value| value.trim().to_string()) {
                Some(value) if !value.is_empty() => {
                    self.secrets.set(&key, &SecretString::new(value)).await?;
                }
                _ => {
                    self.secrets.delete(&key).await?;
                }
            }
            return Ok(SecretPresence::default());
        }
        self.db
            .get_account(account_id)
            .await?
            .ok_or_else(|| CoreError::not_found(format!("Ящик #{account_id}")))?;
        let key = SecretKey::new(account_id, kind);
        match value.map(|value| value.trim().to_string()) {
            Some(value) if !value.is_empty() => {
                self.store_secret(account_id, kind, &value).await?;
            }
            _ => {
                self.secrets.delete(&key).await?;
                self.db.clear_secret_ref(account_id, kind).await?;
            }
        }
        self.db.secret_presence(account_id).await
    }

    pub async fn delete_secret(&self, account_id: AccountId, kind: SecretKind) -> Result<()> {
        self.set_secret(account_id, kind, None).await.map(|_| ())
    }

    pub async fn delete_account(
        self: &Arc<Self>,
        account_id: AccountId,
        delete_archive: bool,
    ) -> Result<()> {
        let account = self
            .db
            .get_account(account_id)
            .await?
            .ok_or_else(|| CoreError::not_found(format!("Ящик #{account_id}")))?;
        for kind in SecretKind::ALL {
            let _ = self.secrets.delete(&SecretKey::new(account_id, kind)).await;
        }
        self.db.delete_account(account_id).await?;
        if delete_archive {
            let settings = self.settings().await;
            let dir = settings.archive_dir.join(account.account_dir());
            if dir.exists() && dir.starts_with(&settings.archive_dir) {
                tokio::fs::remove_dir_all(&dir).await?;
            }
        }
        Ok(())
    }

    pub async fn test_connection(
        &self,
        account_id: AccountId,
        kinds: Vec<DataKind>,
    ) -> Result<Vec<TestResult>> {
        let account = self
            .db
            .get_account(account_id)
            .await?
            .ok_or_else(|| CoreError::not_found(format!("Ящик #{account_id}")))?;
        let kinds = if kinds.is_empty() {
            DataKind::ALL.to_vec()
        } else {
            kinds
        };
        let mut results = Vec::new();
        for kind in kinds {
            let secret = self.secret(account_id, kind.secret_kind()).await?;
            let Some(secret) = secret else {
                let message = if kind == DataKind::Mail && account.imap.auth == ImapAuth::OAuth2 {
                    "Вход через Google OAuth не выполнен. Откройте «Ящики» и нажмите «Войти через Google»."
                } else {
                    "Пароль приложения не задан"
                };
                results.push(TestResult {
                    kind,
                    ok: false,
                    error: Some(message.into()),
                });
                continue;
            };
            if !kind_configured(&account, kind) {
                results.push(TestResult {
                    kind,
                    ok: false,
                    error: Some("Сервер для этого типа данных не настроен".into()),
                });
                continue;
            }
            match self.build_source(&account, kind, secret).await {
                Ok(source) => match source.probe().await {
                    Ok(()) => results.push(TestResult {
                        kind,
                        ok: true,
                        error: None,
                    }),
                    Err(error) => results.push(TestResult {
                        kind,
                        ok: false,
                        error: Some(error.to_string()),
                    }),
                },
                Err(error) => results.push(TestResult {
                    kind,
                    ok: false,
                    error: Some(error.to_string()),
                }),
            }
        }
        Ok(results)
    }

    pub async fn import_accounts(&self, content: &str) -> Result<ImportReport> {
        let rows = csv::parse_accounts(content)?;
        let mut report = ImportReport::new();
        for row in rows {
            let existing = self.db.account_by_email(&row.email).await?;
            let provider = existing
                .as_ref()
                .map(|account| account.provider)
                .unwrap_or_else(|| Provider::detect(&row.email));
            let mut imap = existing
                .as_ref()
                .map(|account| account.imap.clone())
                .unwrap_or_else(|| provider.default_imap());
            if let Some(host) = row.imap_host.as_deref() {
                imap.host = host.trim().to_string();
            }
            if let Some(port) = row.imap_port {
                imap.port = port;
                imap.security = if port == 143 {
                    TlsMode::StartTls
                } else {
                    TlsMode::Implicit
                };
            }
            let webdav = existing
                .as_ref()
                .map(|account| account.webdav.clone())
                .unwrap_or_else(|| provider.default_webdav());
            let caldav = existing
                .as_ref()
                .map(|account| account.caldav.clone())
                .unwrap_or_else(|| provider.default_caldav());
            let carddav = existing
                .as_ref()
                .map(|account| account.carddav.clone())
                .unwrap_or_else(|| provider.default_carddav());
            let files_mode = existing
                .as_ref()
                .map(|account| account.files_mode)
                .unwrap_or_else(|| provider.default_files_mode());
            let draft = AccountDraft {
                email: row.email.clone(),
                display_name: existing
                    .as_ref()
                    .and_then(|account| account.display_name.clone()),
                provider: Some(provider),
                enabled: existing
                    .as_ref()
                    .map(|account| account.enabled)
                    .unwrap_or(true),
                imap,
                webdav,
                files_mode,
                caldav,
                carddav,
                secrets: SecretInput {
                    mail: row.mail_password.clone(),
                    files: row.files_password.clone(),
                    contacts: row.contacts_password.clone(),
                    calendar: row.calendar_password.clone(),
                },
            };
            match self.db.save_account(&draft).await {
                Ok(account) => match self.apply_secret_input(account.id, &draft.secrets).await {
                    Ok(()) => {
                        if existing.is_some() {
                            report.updated += 1;
                        } else {
                            report.created += 1;
                        }
                    }
                    Err(error) => report
                        .errors
                        .push(format!("{}: секреты не сохранены: {error}", row.email)),
                },
                Err(error) => report.errors.push(format!("{}: {error}", row.email)),
            }
        }
        Ok(report)
    }

    pub fn export_template(&self) -> String {
        csv::accounts_template()
    }

    pub fn export_restore_template(&self) -> String {
        csv::restore_template()
    }

    // ------------------------------------------------------------------
    // Backup
    // ------------------------------------------------------------------

    pub async fn start_backup(
        self: &Arc<Self>,
        account_ids: Vec<AccountId>,
        trigger: RunTrigger,
    ) -> Result<String> {
        let all = if account_ids.is_empty() {
            self.db.list_accounts(true).await?
        } else {
            let mut accounts = Vec::new();
            for id in account_ids {
                if let Some(account) = self.db.get_account(id).await? {
                    accounts.push(account);
                }
            }
            accounts
        };
        if all.is_empty() {
            return Err(CoreError::invalid("Нет ящиков для резервного копирования"));
        }
        let run_lock = match RunLock::acquire(&self.paths.data_dir) {
            Ok(Some(lock)) => lock,
            Ok(None) => {
                return Err(CoreError::invalid(
                    "Резервное копирование уже выполняется другим процессом (GUI или службой)",
                ))
            }
            Err(error) => {
                return Err(CoreError::invalid(format!(
                    "Не удалось создать блокировку запуска: {error}"
                )))
            }
        };
        let busy: HashSet<AccountId> = {
            let active = self.active_runs.lock().await;
            active
                .values()
                .flat_map(|run| run.account_ids.iter().copied())
                .collect()
        };
        let accounts: Vec<Account> = all
            .into_iter()
            .filter(|account| !busy.contains(&account.id))
            .collect();
        if accounts.is_empty() {
            return Err(CoreError::invalid(
                "Все выбранные ящики уже копируются. Дождитесь завершения или остановите запуск.",
            ));
        }

        let run_id = Uuid::new_v4().to_string();
        self.db
            .create_backup_run(&run_id, trigger, &accounts)
            .await?;
        let token = CancellationToken::new();
        {
            let mut active = self.active_runs.lock().await;
            active.insert(
                run_id.clone(),
                ActiveRunState {
                    trigger,
                    started_at: Utc::now(),
                    account_ids: accounts.iter().map(|account| account.id).collect(),
                    emails: accounts
                        .iter()
                        .map(|account| account.email.clone())
                        .collect(),
                    token: token.clone(),
                    _lock: Some(run_lock),
                },
            );
        }
        let service = self.clone();
        let id = run_id.clone();
        tokio::spawn(async move {
            service.run_backup(id, accounts, trigger, token).await;
        });
        Ok(run_id)
    }

    pub async fn stop_backup(&self, run_id: &str) -> Result<bool> {
        let mut active = self.active_runs.lock().await;
        match active.get_mut(run_id) {
            Some(state) => {
                state.token.cancel();
                Ok(true)
            }
            None => Ok(false),
        }
    }

    pub async fn active_runs(&self) -> Vec<ActiveRun> {
        let active = self.active_runs.lock().await;
        active
            .iter()
            .map(|(run_id, state)| ActiveRun {
                run_id: run_id.clone(),
                trigger: state.trigger,
                started_at: state.started_at,
                account_ids: state.account_ids.clone(),
                emails: state.emails.clone(),
                cancelling: state.token.is_cancelled(),
            })
            .collect()
    }

    async fn run_backup(
        self: Arc<Self>,
        run_id: String,
        accounts: Vec<Account>,
        trigger: RunTrigger,
        token: CancellationToken,
    ) {
        let settings = self.settings().await;
        let accounts_total = accounts.len() as i64;
        tracing::info!(
            run_id = %run_id,
            accounts = accounts.len(),
            trigger = ?trigger,
            parallel = settings.validated_parallelism(),
            archive = %settings.archive_dir.display(),
            "backup run started"
        );
        let semaphore = Arc::new(Semaphore::new(settings.validated_parallelism()));
        let mut tasks = Vec::new();
        for account in accounts {
            let service = self.clone();
            let run_id = run_id.clone();
            let token = token.clone();
            let semaphore = semaphore.clone();
            tasks.push(tokio::spawn(async move {
                let permit = semaphore.acquire_owned().await;
                let result = service
                    .run_backup_account(&run_id, account.clone(), token)
                    .await;
                drop(permit);
                // Publish per-account completion from the task itself. The
                // collector below awaits tasks in spawn order, so a slow
                // account must not delay UI updates for already finished ones.
                match &result {
                    Ok((status, _, account_errors)) => {
                        service.events.publish(ServiceEvent::BackupAccountDone {
                            run_id: run_id.clone(),
                            account_id: account.id,
                            email: account.email.clone(),
                            status: status.clone(),
                            error: (!account_errors.is_empty()).then(|| account_errors.join("; ")),
                        });
                    }
                    Err(error) => {
                        service.events.publish(ServiceEvent::BackupAccountDone {
                            run_id: run_id.clone(),
                            account_id: account.id,
                            email: account.email.clone(),
                            status: RunStatus::Failed,
                            error: Some(error.to_string()),
                        });
                    }
                }
                (account, result)
            }));
        }

        let mut stats = RunStats::default();
        let mut done = 0_i64;
        let mut failed = 0_i64;
        let mut errors = Vec::new();
        let mut cancelled = false;
        for task in tasks {
            match task.await {
                Ok((account, Ok((status, account_stats, account_errors)))) => {
                    stats.bytes = stats.bytes.saturating_add(account_stats.bytes);
                    stats.mail_items += account_stats.mail_items;
                    stats.files += account_stats.files;
                    stats.contacts += account_stats.contacts;
                    stats.calendar += account_stats.calendar;
                    stats.skipped += account_stats.skipped;
                    stats.errors += account_stats.errors;
                    match status {
                        RunStatus::Success | RunStatus::Partial => done += 1,
                        RunStatus::Cancelled => {
                            cancelled = true;
                            failed += 1;
                        }
                        _ => failed += 1,
                    }
                    if !account_errors.is_empty() {
                        errors.push(format!("{}: {}", account.email, account_errors.join("; ")));
                    }
                }
                Ok((account, Err(error))) => {
                    failed += 1;
                    tracing::error!(
                        run_id = %run_id,
                        account = %account.email,
                        error = %error,
                        "account backup task failed"
                    );
                    errors.push(format!("{}: {error}", account.email));
                }
                Err(join) => {
                    failed += 1;
                    tracing::error!(
                        run_id = %run_id,
                        error = %join,
                        "account backup task panicked"
                    );
                    errors.push(format!("Задача ящика завершилась аварийно: {join}"));
                }
            }
        }

        let status = if cancelled || token.is_cancelled() {
            RunStatus::Cancelled
        } else if failed == 0 {
            RunStatus::Success
        } else if done > 0 {
            RunStatus::Partial
        } else {
            RunStatus::Failed
        };
        let error = if errors.is_empty() {
            None
        } else {
            Some(errors.join("\n"))
        };
        tracing::info!(
            run_id = %run_id,
            status = ?status,
            done,
            failed,
            bytes = stats.bytes,
            "backup run finished"
        );
        if let Err(error) = self
            .db
            .finish_backup_run(&run_id, status, Some(&stats), error.as_deref())
            .await
        {
            tracing::error!(%error, "Не удалось завершить запись запуска");
        }
        if status != RunStatus::Cancelled {
            if let Err(error) = self.sync_s3().await {
                tracing::warn!(%error, "Не удалось синхронизировать архив с S3");
            }
        }
        self.active_runs.lock().await.remove(&run_id);
        self.events.publish(ServiceEvent::BackupDone {
            run_id: run_id.clone(),
            status,
            accounts_done: done,
            accounts_failed: failed,
            stats: stats.clone(),
        });
        self.notify_run(
            &run_id,
            trigger,
            status,
            &stats,
            error.as_deref(),
            accounts_total,
            done,
            failed,
        )
        .await;
    }

    async fn run_backup_account(
        &self,
        run_id: &str,
        account: Account,
        token: CancellationToken,
    ) -> Result<(RunStatus, RunStats, Vec<String>)> {
        self.db.start_run_account(run_id, account.id).await?;
        let settings = self.settings().await;
        self.detect_lost_archive(&account, &settings).await?;
        tracing::info!(
            run_id,
            account = %account.email,
            account_id = account.id,
            "account backup started"
        );
        let mut stats = RunStats::default();
        let mut errors: Vec<String> = Vec::new();
        let mut any_success = false;
        let mut cancelled = false;
        let previous_success: HashSet<DataKind> = self
            .db
            .kind_statuses(account.id)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|status| status.last_success_at.is_some())
            .map(|status| status.kind)
            .collect();

        for kind in DataKind::ALL {
            if token.is_cancelled() {
                cancelled = true;
                break;
            }
            let secret = self.secret(account.id, kind.secret_kind()).await?;
            let Some(secret) = secret else {
                let should_warn = (kind == DataKind::Mail && kind_configured(&account, kind))
                    || previous_success.contains(&kind);
                if should_warn {
                    let message = if kind == DataKind::Mail && account.imap.auth == ImapAuth::OAuth2
                    {
                        "Почта: вход через Google OAuth не выполнен. Откройте «Ящики» и нажмите «Войти через Google».".to_string()
                    } else {
                        format!(
                            "{}: не задан пароль приложения. Введите его в разделе «Ящики».",
                            kind_title(kind)
                        )
                    };
                    self.db
                        .set_kind_status(
                            account.id,
                            kind,
                            KindState::Error,
                            Some(&message),
                            None,
                            Some(run_id),
                        )
                        .await?;
                    errors.push(message.clone());
                    stats.errors += 1;
                    self.publish_error(run_id, &account, kind, &message);
                } else {
                    self.db
                        .set_kind_status(
                            account.id,
                            kind,
                            KindState::NotConfigured,
                            None,
                            None,
                            Some(run_id),
                        )
                        .await?;
                }
                continue;
            };
            if !kind_configured(&account, kind) {
                let message = format!(
                    "{}: сервер не настроен в параметрах ящика",
                    kind_title(kind)
                );
                self.db
                    .set_kind_status(
                        account.id,
                        kind,
                        KindState::Error,
                        Some(&message),
                        None,
                        Some(run_id),
                    )
                    .await?;
                errors.push(message.clone());
                stats.errors += 1;
                self.publish_error(run_id, &account, kind, &message);
                continue;
            }
            let base_source = match self.build_source(&account, kind, secret.clone()).await {
                Ok(source) => source,
                Err(error) => {
                    self.db
                        .set_kind_status(
                            account.id,
                            kind,
                            KindState::Error,
                            Some(&error.to_string()),
                            None,
                            Some(run_id),
                        )
                        .await?;
                    errors.push(format!("{}: {error}", kind_title(kind)));
                    stats.errors += 1;
                    self.publish_error(run_id, &account, kind, &error.to_string());
                    continue;
                }
            };
            self.db
                .set_kind_status(
                    account.id,
                    kind,
                    KindState::Running,
                    None,
                    None,
                    Some(run_id),
                )
                .await?;
            tracing::info!(
                run_id,
                account = %account.email,
                kind = kind.as_str(),
                "kind sync started"
            );

            let encryption_key = if settings.encrypt_archive {
                Some(self.ensure_archive_key().await?)
            } else {
                None
            };
            let sink = Arc::new(
                ArchiveSink::new(
                    self.db.clone(),
                    settings.archive_dir.clone(),
                    account.clone(),
                    kind,
                    settings.retention.versions_to_keep() as u32,
                )
                .with_compression(settings.compress_archive)
                .with_encryption(encryption_key),
            );
            let sync_state = Arc::new(DbSyncState::new(self.db.clone(), account.id));
            let repair_ids = self
                .db
                .needs_repair(account.id, kind)
                .await
                .unwrap_or_default();
            if let Err(error) = sink.begin().await {
                let message = format!("{}: {error}", kind_title(kind));
                errors.push(message.clone());
                stats.errors += 1;
                self.db
                    .set_kind_status(
                        account.id,
                        kind,
                        KindState::Error,
                        Some(&error.to_string()),
                        None,
                        Some(run_id),
                    )
                    .await?;
                self.publish_error(run_id, &account, kind, &error.to_string());
                continue;
            }
            let mut sync_attempt = 0_u32;
            let result = loop {
                sync_attempt += 1;
                let source = if sync_attempt == 1 {
                    base_source.clone()
                } else {
                    match self.build_source(&account, kind, secret.clone()).await {
                        Ok(source) => source,
                        Err(error) => break Err(error),
                    }
                };
                let ctx = SyncContext {
                    run_id: run_id.to_string(),
                    account: account.clone(),
                    sink: sink.clone(),
                    state: sync_state.clone(),
                    progress: self.progress_sink(),
                    cancel: token.clone(),
                    repair_ids: repair_ids.clone(),
                };
                let attempt_result = source.sync(ctx).await;
                match attempt_result {
                    Err(error)
                        if sync_attempt < 3
                            && is_retryable_imap_error(
                                &error,
                                account.imap.auth == ImapAuth::OAuth2,
                            ) =>
                    {
                        tracing::warn!(
                            run_id,
                            account = %account.email,
                            attempt = sync_attempt,
                            error = %error,
                            "IMAP sync failed with a transient error; retrying with a fresh session/token"
                        );
                        tokio::time::sleep(Duration::from_secs(3 * sync_attempt as u64)).await;
                    }
                    other => break other,
                }
            };
            if let Err(error) = sink.finish().await {
                tracing::warn!(%error, kind = kind.as_str(), "Не удалось записать checksums");
            }
            match result {
                Ok(report) => {
                    tracing::info!(
                        run_id,
                        account = %account.email,
                        kind = kind.as_str(),
                        seen = report.seen,
                        written = report.written,
                        skipped = report.skipped,
                        missing = report.missing,
                        bytes = report.bytes,
                        "kind sync finished"
                    );
                    stats.add(kind, report.written, report.bytes, report.skipped);
                    any_success = true;
                    self.db
                        .set_kind_status(
                            account.id,
                            kind,
                            KindState::Ok,
                            None,
                            Some(Utc::now()),
                            Some(run_id),
                        )
                        .await?;
                }
                Err(error) if error.is_cancelled() => {
                    self.db
                        .set_kind_status(
                            account.id,
                            kind,
                            KindState::Cancelled,
                            Some("Остановлено пользователем"),
                            None,
                            Some(run_id),
                        )
                        .await?;
                    cancelled = true;
                    break;
                }
                Err(error) => {
                    let message = format!("{}: {error}", kind_title(kind));
                    errors.push(message.clone());
                    stats.errors += 1;
                    self.db
                        .set_kind_status(
                            account.id,
                            kind,
                            KindState::Error,
                            Some(&error.to_string()),
                            None,
                            Some(run_id),
                        )
                        .await?;
                    self.publish_error(run_id, &account, kind, &error.to_string());
                }
            }
        }

        if any_success && !cancelled {
            let snapshots = SnapshotService::new(self.db.clone(), settings.archive_dir.clone());
            if let Err(error) = snapshots
                .create(&account, Some(run_id), &settings.retention)
                .await
            {
                tracing::warn!(%error, "Не удалось создать снимок архива");
            }
            if let Err(error) =
                write_account_checksums(&self.db, &settings.archive_dir, &account).await
            {
                tracing::warn!(%error, "Не удалось записать checksums.sha256");
            }
            if let Err(error) = self.cleanup_account(&account, &settings).await {
                tracing::warn!(%error, "Ошибка применения политики хранения");
            }
        }

        let status = if cancelled || token.is_cancelled() {
            RunStatus::Cancelled
        } else if errors.is_empty() {
            RunStatus::Success
        } else if any_success {
            RunStatus::Partial
        } else {
            RunStatus::Failed
        };
        let error = if errors.is_empty() {
            None
        } else {
            Some(errors.join("\n"))
        };
        tracing::info!(
            run_id,
            account = %account.email,
            status = ?status,
            errors = errors.len(),
            "account backup finished"
        );
        self.db
            .finish_run_account(run_id, account.id, status, Some(&stats), error.as_deref())
            .await?;
        Ok((status, stats, errors))
    }

    fn publish_error(&self, run_id: &str, account: &Account, kind: DataKind, message: &str) {
        tracing::warn!(
            run_id,
            account = %account.email,
            kind = kind.as_str(),
            message,
            "backup kind error"
        );
        self.events.publish(ServiceEvent::BackupError {
            run_id: run_id.to_string(),
            account_id: account.id,
            email: account.email.clone(),
            kind: Some(kind),
            message: message.to_string(),
        });
    }

    async fn build_source(
        &self,
        account: &Account,
        kind: DataKind,
        secret: SecretString,
    ) -> Result<Arc<dyn BackupSource>> {
        match kind {
            DataKind::Mail => {
                let credential = if account.imap.auth == ImapAuth::OAuth2 {
                    self.oauth_mail_credential(secret.expose()).await?
                } else {
                    secret
                };
                Ok(Arc::new(ImapSource::new(account, credential)))
            }
            DataKind::Files => match account.files_mode {
                mailbackup_core::FilesMode::WebDav => {
                    Ok(Arc::new(WebDavSource::new(account, secret)?))
                }
                mailbackup_core::FilesMode::YandexRest => {
                    Ok(Arc::new(YandexDiskRestSource::new(account, secret)?))
                }
            },
            DataKind::Contacts => Ok(Arc::new(CardDavSource::contacts(account, secret)?)),
            DataKind::Calendar => Ok(Arc::new(CalDavSource::calendar(account, secret)?)),
        }
    }

    /// The user may delete the archive folder outside the application. The
    /// database still knows every item, so IMAP cursors would otherwise skip
    /// all bodies. Mark local files missing and let `needs_repair` force a
    /// re-download through the normal sink path.
    async fn detect_lost_archive(&self, account: &Account, settings: &Settings) -> Result<()> {
        let root = account_root(&settings.archive_dir, account);
        // Check each kind directory, not just the account root: a previous
        // failed run may have recreated `mail/` as an empty directory.
        for kind in DataKind::ALL {
            let directory = root.join(kind.archive_dir());
            if !directory_contains_file(&directory).await {
                let count = self.db.mark_missing_kind(account.id, kind).await?;
                if count > 0 {
                    tracing::warn!(
                        account = %account.email,
                        kind = kind.as_str(),
                        items = count,
                        path = %directory.display(),
                        "Файлы архива отсутствуют: объекты помечены для повторной загрузки"
                    );
                }
            }
        }
        Ok(())
    }

    async fn cleanup_account(&self, account: &Account, settings: &Settings) -> Result<()> {
        let items = self.db.list_items(account.id, None, true).await?;
        let rules = self.db.list_retention_rules().await?;
        for item in items {
            if item.status != ItemStatus::DeletedRemote || item.legal_hold {
                continue;
            }
            let Some(deleted_at) = item.deleted_at else {
                continue;
            };
            let rule = best_retention_rule(&rules, account.id, item.kind, &item.scope);
            let days = rule
                .map(|rule| rule.deleted_remote_days)
                .unwrap_or(settings.retention.deleted_remote_days);
            let should_purge = days
                .map(|days| {
                    Utc::now().signed_duration_since(deleted_at).num_days() >= i64::from(days)
                })
                .unwrap_or(false);
            if !should_purge {
                continue;
            }
            let path = settings
                .archive_dir
                .join(account.account_dir())
                .join(&item.relative_path);
            tokio::fs::remove_file(&path).await.ok();
            self.db
                .delete_checksum(account.id, item.kind, &item.relative_path)
                .await?;
            self.db.delete_item(item.id).await?;
        }
        Ok(())
    }

    async fn notify_run(
        &self,
        run_id: &str,
        trigger: RunTrigger,
        status: RunStatus,
        stats: &RunStats,
        error: Option<&str>,
        accounts_total: i64,
        accounts_done: i64,
        accounts_failed: i64,
    ) {
        let settings = self.settings().await;
        if !settings.smtp.enabled {
            return;
        }
        let send = match settings.smtp.notify {
            mailbackup_core::NotifyMode::Never => false,
            mailbackup_core::NotifyMode::Always => true,
            mailbackup_core::NotifyMode::Errors => {
                matches!(
                    status,
                    RunStatus::Failed | RunStatus::Cancelled | RunStatus::Partial
                )
            }
        };
        if !send {
            return;
        }
        let password = match self.secret(0, SecretKind::Smtp).await {
            Ok(Some(secret)) => secret.expose().to_string(),
            _ => String::new(),
        };
        let details = self.db.run_details(run_id).await.ok();
        let run = details.as_ref().map(|details| &details.run);
        let accounts = details
            .as_ref()
            .map(|details| details.accounts.as_slice())
            .unwrap_or(&[]);
        let report = RunReport {
            run_id,
            trigger: run.map(|run| run.trigger).unwrap_or(trigger),
            status: run.map(|run| run.status).unwrap_or(status),
            started_at: run.map(|run| run.started_at).unwrap_or_else(Utc::now),
            finished_at: run.and_then(|run| run.finished_at),
            accounts_total: run.map(|run| run.accounts_total).unwrap_or(accounts_total),
            accounts_done: run.map(|run| run.accounts_done).unwrap_or(accounts_done),
            accounts_failed: run
                .map(|run| run.accounts_failed)
                .unwrap_or(accounts_failed),
            stats: run
                .and_then(|run| run.stats.clone())
                .unwrap_or_else(|| stats.clone()),
            error: run.and_then(|run| run.error.as_deref()).or(error),
            accounts,
            archive_dir: Some(settings.archive_dir.as_path()),
            next_run: if settings.schedule.enabled {
                scheduled_next(&settings.schedule)
            } else {
                None
            },
            schedule_enabled: settings.schedule.enabled,
            generated_at: Utc::now(),
        };
        let rendered = render_run_report(&report);
        let notifier = SmtpNotifier::new(settings.smtp.clone(), password);
        if let Err(error) = mailbackup_core::Notifier::notify_html(
            &notifier,
            &rendered.subject,
            &rendered.plain,
            &rendered.html,
        )
        .await
        {
            tracing::warn!(%error, "Не удалось отправить SMTP-уведомление");
        }
    }

    pub async fn set_smtp_password(&self, password: Option<String>) -> Result<()> {
        self.set_secret(0, SecretKind::Smtp, password)
            .await
            .map(|_| ())
    }

    pub async fn set_s3_password(&self, password: Option<String>) -> Result<()> {
        self.set_secret(0, SecretKind::S3, password)
            .await
            .map(|_| ())
    }

    // ------------------------------------------------------------------
    // Google OAuth 2.0 (Gmail IMAP)
    // ------------------------------------------------------------------

    pub async fn oauth_client_secret_present(&self) -> bool {
        self.secrets
            .contains(&SecretKey::new(0, SecretKind::OAuthClient))
            .await
            .unwrap_or(false)
    }

    /// True when this binary was built with the built-in MailBackup-Rust
    /// Google OAuth client (build-time ID supplied by the developer/CI).
    pub fn oauth_builtin_client_available(&self) -> bool {
        crate::oauth_client::builtin_google_client_configured()
    }

    /// Stores the Google "Desktop app" OAuth client secret in the global
    /// secret slot. It is never written to SQLite or returned to the UI.
    pub async fn set_oauth_client_secret(&self, secret: Option<String>) -> Result<()> {
        let key = SecretKey::new(0, SecretKind::OAuthClient);
        match secret.map(|value| value.trim().to_string()) {
            Some(value) if !value.is_empty() => {
                self.secrets.set(&key, &SecretString::new(value)).await
            }
            _ => {
                self.secrets.delete(&key).await?;
                Ok(())
            }
        }
    }

    /// Imports a Google `client_secret_*.json` file (Desktop app OAuth client):
    /// stores a per-install custom Client ID in settings and the public Client
    /// Secret in the configured secret vault. The returned settings contain no
    /// secret. Existing custom configurations keep using that client.
    pub async fn import_google_oauth_client_json(
        self: &Arc<Self>,
        content: &str,
    ) -> Result<Settings> {
        let client = crate::oauth::parse_client_json(content)?;
        let mut settings = self.settings().await;
        settings.oauth_client_id = client.client_id;
        let saved = self.save_settings(settings).await?;
        self.set_oauth_client_secret(Some(client.client_secret))
            .await?;
        Ok(saved)
    }

    /// Removes the per-install custom OAuth client and returns to the embedded
    /// MailBackup-Rust client. Refresh tokens issued to the old client are
    /// client-bound, so affected Gmail accounts need a new sign-in.
    pub async fn clear_google_oauth_override(self: &Arc<Self>) -> Result<Settings> {
        let mut settings = self.settings().await;
        settings.oauth_client_id.clear();
        let saved = self.save_settings(settings).await?;
        self.set_oauth_client_secret(None).await?;
        Ok(saved)
    }

    /// Resolves the OAuth client: an explicit per-install custom client when
    /// configured, otherwise the embedded developer client (or a developer's
    /// compile-time override).
    async fn google_oauth_client(&self) -> Result<crate::oauth_client::OAuthClient> {
        let client_id = self.settings().await.oauth_client_id.trim().to_string();
        if !client_id.is_empty() {
            let client_secret = self
                .secrets
                .get(&SecretKey::new(0, SecretKind::OAuthClient))
                .await?
                .map(|value| value.expose().to_string());
            return crate::oauth_client::custom_google_client(client_id, client_secret);
        }
        let client = crate::oauth_client::embedded_google_client();
        if client.client_id.trim().is_empty() {
            return Err(CoreError::config(
                "В сборку не встроен Google OAuth Client ID. Соберите приложение с MAILBACKUP_GOOGLE_CLIENT_ID.",
            ));
        }
        Ok(client)
    }

    /// If a legacy per-install override is identical to the embedded developer
    /// client, switch to the embedded client and remove the redundant vault
    /// entry. Refresh tokens are issued to the same Client ID, so no re-sign-in
    /// is needed. A genuinely different custom client is preserved.
    async fn migrate_equivalent_custom_oauth_client(self: &Arc<Self>) -> Result<()> {
        let mut settings = self.settings().await;
        if settings.oauth_client_id.trim().is_empty() {
            return Ok(());
        }
        let embedded = crate::oauth_client::embedded_google_client();
        if !settings
            .oauth_client_id
            .trim()
            .eq_ignore_ascii_case(embedded.client_id.trim())
        {
            return Ok(());
        }
        let stored_secret = self
            .secrets
            .get(&SecretKey::new(0, SecretKind::OAuthClient))
            .await?
            .map(|value| value.expose().to_string())
            .unwrap_or_default();
        let equivalent = match (stored_secret.trim(), embedded.client_secret.as_deref()) {
            ("", None) => true,
            (stored, Some(embedded)) => stored == embedded.trim(),
            _ => false,
        };
        if !equivalent {
            return Ok(());
        }
        settings.oauth_client_id.clear();
        self.save_settings(settings).await?;
        let _ = self.set_oauth_client_secret(None).await;
        tracing::info!("OAuth override matches built-in client; using built-in client");
        Ok(())
    }

    /// Exchanges an account refresh token for a short-lived IMAP access token.
    pub(crate) async fn oauth_mail_credential(&self, refresh_token: &str) -> Result<SecretString> {
        let client = self.google_oauth_client().await?;
        crate::oauth::refresh_access_token(
            &client.client_id,
            client.client_secret.as_deref(),
            refresh_token,
        )
        .await
        .map(SecretString::new)
    }

    /// Starts the installed-app loopback flow, stores the returned refresh
    /// token in the account's mail secret slot and verifies IMAP with it.
    pub async fn connect_gmail_oauth<F>(&self, account_id: AccountId, open_browser: F) -> Result<()>
    where
        F: FnOnce(&str) -> std::result::Result<(), String>,
    {
        let account = self
            .db
            .get_account(account_id)
            .await?
            .ok_or_else(|| CoreError::not_found(format!("Ящик #{account_id}")))?;
        if account.imap.auth != ImapAuth::OAuth2 {
            return Err(CoreError::invalid(
                "Для ящика выбран вход по паролю. Выберите OAuth 2.0 в настройках ящика.",
            ));
        }
        if account.provider != Provider::Gmail {
            return Err(CoreError::config(
                "OAuth 2.0 пока поддерживается только для Gmail.",
            ));
        }
        let client = self.google_oauth_client().await?;
        let tokens = crate::oauth::authorize_google(
            &client.client_id,
            client.client_secret.as_deref(),
            &account.email,
            open_browser,
        )
        .await?;
        if let Some(id_token) = tokens.id_token.as_deref() {
            if let Some(authorized_email) = crate::oauth::email_from_id_token(id_token) {
                if !authorized_email.eq_ignore_ascii_case(&account.email) {
                    return Err(CoreError::protocol(
                        "OAuth",
                        format!(
                            "В браузере выбран аккаунт Google {authorized_email}, а ящик в MailBackup-Rust — {}. Повторите вход и выберите нужный аккаунт.",
                            account.email
                        ),
                    ));
                }
            }
        }
        let refresh_token = tokens
            .refresh_token
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                CoreError::protocol(
                    "OAuth",
                    "Google не вернул refresh token. Отзовите доступ MailBackup-Rust в настройках безопасности аккаунта Google и повторите вход.",
                )
            })?
            .to_string();
        self.store_secret(account.id, SecretKind::Mail, &refresh_token)
            .await?;
        if !account.imap.is_configured() {
            return Ok(());
        }
        let source = ImapSource::new(&account, SecretString::new(tokens.access_token));
        if let Err(error) = source.probe().await {
            return Err(CoreError::protocol(
                "OAuth",
                format!(
                    "Вход через Google выполнен и токен сохранён, но IMAP Gmail недоступен: {error}. Включите IMAP в Gmail: Настройки → «Пересылка и POP/IMAP»."
                ),
            ));
        }
        Ok(())
    }

    pub async fn list_runs(&self, limit: i64) -> Result<Vec<mailbackup_core::BackupRun>> {
        self.db.list_runs(limit).await
    }

    pub async fn run_details(&self, run_id: &str) -> Result<RunDetails> {
        self.db.run_details(run_id).await
    }

    pub async fn snapshots(&self, account_id: AccountId) -> Result<Vec<Snapshot>> {
        let settings = self.settings().await;
        SnapshotService::new(self.db.clone(), settings.archive_dir)
            .list(account_id)
            .await
    }

    // ------------------------------------------------------------------
    // Secrets helper
    // ------------------------------------------------------------------

    pub async fn secret(
        &self,
        account_id: AccountId,
        kind: SecretKind,
    ) -> Result<Option<SecretString>> {
        self.secrets.get(&SecretKey::new(account_id, kind)).await
    }

    /// True only when the lock is enabled *and* a password hash exists.
    pub async fn app_lock_status(&self) -> bool {
        self.settings().await.lock_enabled
            && self
                .secret(0, SecretKind::AppLock)
                .await
                .ok()
                .flatten()
                .is_some()
    }

    pub async fn verify_app_lock_password(&self, password: &str) -> Result<bool> {
        let Some(hash) = self.secret(0, SecretKind::AppLock).await? else {
            return Ok(false);
        };
        Ok(crate::applock::verify_password(password, hash.expose()))
    }

    pub async fn configure_app_lock(
        self: &Arc<Self>,
        enabled: bool,
        timeout_minutes: u32,
        password: Option<String>,
    ) -> Result<Settings> {
        let key = SecretKey::new(0, SecretKind::AppLock);
        if let Some(password) = password.filter(|value| !value.trim().is_empty()) {
            let hash = crate::applock::hash_password(&password)?;
            self.secrets.set(&key, &SecretString::new(hash)).await?;
        }
        if enabled && self.secret(0, SecretKind::AppLock).await?.is_none() {
            return Err(CoreError::invalid("Задайте пароль для защиты приложения"));
        }
        if !enabled {
            let _ = self.secrets.delete(&key).await;
        }
        let mut settings = self.settings().await;
        settings.lock_enabled = enabled;
        settings.lock_timeout_minutes = if enabled {
            timeout_minutes.clamp(1, 240)
        } else {
            timeout_minutes.min(240)
        };
        self.save_settings(settings).await
    }

    // ------------------------------------------------------------------
    // Scheduler
    // ------------------------------------------------------------------

    pub async fn start_scheduler(self: &Arc<Self>) {
        let mut guard = self.scheduler.lock().await;
        if let Some(handle) = guard.take() {
            handle.abort();
        }
        let spec = self.settings.read().await.schedule.clone();
        let next = scheduled_next(&spec);
        *self.next_run.write().await = next;
        if !spec.enabled {
            return;
        }
        let service = self.clone();
        let handle = tokio::spawn(async move {
            service.scheduler_loop().await;
        });
        *guard = Some(handle);
    }

    pub async fn restart_scheduler(self: &Arc<Self>) {
        self.start_scheduler().await;
    }

    pub async fn shutdown(self: &Arc<Self>) {
        if let Some(handle) = self.scheduler.lock().await.take() {
            handle.abort();
        }
        let runs: Vec<CancellationToken> = {
            let active = self.active_runs.lock().await;
            active.values().map(|run| run.token.clone()).collect()
        };
        for token in runs {
            token.cancel();
        }
        let restores: Vec<CancellationToken> = {
            let active = self.active_restores.lock().await;
            active.values().map(|state| state.token.clone()).collect()
        };
        for token in restores {
            token.cancel();
        }
    }

    async fn scheduler_loop(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let spec = self.settings.read().await.schedule.clone();
            if !spec.enabled {
                *self.next_run.write().await = None;
                return;
            }
            let next = *self.next_run.read().await;
            let Some(next) = next else {
                *self.next_run.write().await = scheduled_next(&spec);
                continue;
            };
            if Utc::now() < next {
                continue;
            }
            match self.start_backup(Vec::new(), RunTrigger::Schedule).await {
                Ok(run_id) => self
                    .events
                    .publish(ServiceEvent::ScheduleTriggered { run_id }),
                Err(error) => tracing::warn!(%error, "Плановый запуск не начат"),
            }
            *self.next_run.write().await = scheduled_next(&spec);
        }
    }

    pub async fn next_scheduled_run(&self) -> Option<DateTime<Utc>> {
        *self.next_run.read().await
    }

    pub async fn install_os_schedule(&self) -> Result<String> {
        let settings = self.settings().await;
        if !settings.schedule.enabled {
            return Err(CoreError::invalid(
                "Сначала включите расписание в настройках",
            ));
        }
        let cli = os_schedule::find_cli().ok_or_else(|| {
            CoreError::config(
                "Не найден mailbackup-cli рядом с приложением или в PATH. Установите CLI \
                 (входит в релизные артефакты) и повторите.",
            )
        })?;
        os_schedule::install(&settings.schedule, &cli).await
    }

    pub async fn remove_os_schedule(&self) -> Result<String> {
        os_schedule::remove().await
    }

    pub async fn os_schedule_status(&self) -> Result<String> {
        os_schedule::status().await
    }
}

/// Returns true for IMAP failures that a fresh connection and/or a fresh
/// OAuth access token can plausibly recover from. A retry rebuilds the source
/// so OAuth access tokens expired during a multi-hour sync are refreshed.
fn is_retryable_imap_error(error: &CoreError, oauth2: bool) -> bool {
    let message = match error {
        CoreError::Protocol { protocol, message } if *protocol == "IMAP" => message,
        _ => return false,
    };
    let message = message.to_lowercase();
    if message.contains("os error")
        || message.contains("connection lost")
        || message.contains("соединение")
        || message.contains("timed out")
        || message.contains("unexpected eof")
        || message.contains("broken pipe")
    {
        return true;
    }
    oauth2
        && (message.contains("oauth-токен")
            || message.contains("oauth")
            || message.contains("authenticationfailed")
            || message.contains("invalid credentials")
            || message.contains("сервер отклонил логин"))
}

fn scheduled_next(spec: &ScheduleSpec) -> Option<DateTime<Utc>> {
    next_occurrence(spec, Local::now()).map(|value| value.with_timezone(&Utc))
}

fn kind_title(kind: DataKind) -> &'static str {
    match kind {
        DataKind::Mail => "Почта",
        DataKind::Files => "Файлы",
        DataKind::Contacts => "Контакты",
        DataKind::Calendar => "Календарь",
    }
}

async fn directory_contains_file(directory: &std::path::Path) -> bool {
    let mut stack = vec![directory.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(mut entries) = tokio::fs::read_dir(&path).await else {
            continue;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Ok(file_type) = entry.file_type().await else {
                continue;
            };
            if file_type.is_file() {
                return true;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    false
}

fn keyring_service_for(data_dir: &std::path::Path) -> String {
    // Temporary profiles (tests, CLI --data-dir smoke runs) must never touch
    // the real user's Credential Manager namespace.
    if data_dir.starts_with(std::env::temp_dir()) {
        let mut hash = 0xcbf29ce484222325_u64;
        for byte in data_dir.to_string_lossy().to_lowercase().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("{KEYRING_SERVICE}.test-{hash:016x}")
    } else {
        KEYRING_SERVICE.to_string()
    }
}

fn kind_configured(account: &Account, kind: DataKind) -> bool {
    match kind {
        DataKind::Mail => account.imap.is_configured(),
        DataKind::Files => match account.files_mode {
            mailbackup_core::FilesMode::WebDav => account.webdav.is_configured(),
            mailbackup_core::FilesMode::YandexRest => true,
        },
        DataKind::Contacts => account.carddav.is_configured(),
        DataKind::Calendar => account.caldav.is_configured(),
    }
}
