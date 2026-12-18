use chrono::Utc;
use sqlx::sqlite::SqliteRow;
use sqlx::Row;

use mailbackup_core::{
    Account, AccountDraft, AccountId, AccountStatus, CoreError, DataKind, DavConfig, FilesMode,
    ImapAuth, ImapConfig, KindState, Provider, Result, SecretKind, SecretPresence, TlsMode,
    WebDavConfig,
};

use crate::db::{account_email, db_err, parse_ts, row_bool, ts, Database};

fn parse_tls(value: &str) -> TlsMode {
    match value {
        "starttls" => TlsMode::StartTls,
        "plain" => TlsMode::Plain,
        _ => TlsMode::Implicit,
    }
}

fn tls_str(value: TlsMode) -> &'static str {
    match value {
        TlsMode::Implicit => "implicit",
        TlsMode::StartTls => "starttls",
        TlsMode::Plain => "plain",
    }
}

fn parse_imap_auth(value: &str) -> ImapAuth {
    match value {
        "oauth2" => ImapAuth::OAuth2,
        _ => ImapAuth::Password,
    }
}

fn imap_auth_str(value: ImapAuth) -> &'static str {
    match value {
        ImapAuth::Password => "password",
        ImapAuth::OAuth2 => "oauth2",
    }
}

fn parse_files_mode(value: &str) -> FilesMode {
    match value {
        "yandex_rest" => FilesMode::YandexRest,
        _ => FilesMode::WebDav,
    }
}

fn files_mode_str(value: FilesMode) -> &'static str {
    match value {
        FilesMode::WebDav => "webdav",
        FilesMode::YandexRest => "yandex_rest",
    }
}

fn account_from_row(row: &SqliteRow) -> Account {
    Account {
        id: row.get("id"),
        email: row.get("email"),
        display_name: row.get("display_name"),
        provider: Provider::parse(&row.get::<String, _>("provider")),
        enabled: row_bool(row, "enabled"),
        imap: ImapConfig {
            host: row.get("imap_host"),
            port: row.get::<i64, _>("imap_port").clamp(1, 65535) as u16,
            security: parse_tls(&row.get::<String, _>("imap_security")),
            username: row.get("imap_username"),
            auth: parse_imap_auth(&row.get::<String, _>("imap_auth")),
        },
        webdav: WebDavConfig {
            url: row.get("webdav_url"),
            username: row.get("webdav_username"),
        },
        files_mode: parse_files_mode(&row.get::<String, _>("files_mode")),
        caldav: DavConfig {
            url: row.get("caldav_url"),
        },
        carddav: DavConfig {
            url: row.get("carddav_url"),
        },
        created_at: parse_ts(&row.get::<String, _>("created_at")),
        updated_at: parse_ts(&row.get::<String, _>("updated_at")),
    }
}

fn normalize(mut draft: AccountDraft) -> AccountDraft {
    draft.email = draft.email.trim().to_string();
    let provider = draft
        .provider
        .unwrap_or_else(|| Provider::detect(&draft.email));
    draft.provider = Some(provider);
    if draft.imap.host.trim().is_empty() {
        draft.imap = provider.default_imap();
    }
    if draft.webdav.url.trim().is_empty() {
        draft.webdav = provider.default_webdav();
    }
    if draft.caldav.url.trim().is_empty() {
        draft.caldav = provider.default_caldav();
    }
    if draft.carddav.url.trim().is_empty() {
        draft.carddav = provider.default_carddav();
    }
    draft
}

impl Database {
    pub async fn list_accounts(&self, enabled_only: bool) -> Result<Vec<Account>> {
        let sql = if enabled_only {
            "SELECT * FROM accounts WHERE enabled = 1 ORDER BY email COLLATE NOCASE"
        } else {
            "SELECT * FROM accounts ORDER BY email COLLATE NOCASE"
        };
        let rows = sqlx::query(sql)
            .fetch_all(self.pool())
            .await
            .map_err(db_err)?;
        Ok(rows.iter().map(account_from_row).collect())
    }

    pub async fn get_account(&self, id: AccountId) -> Result<Option<Account>> {
        let row = sqlx::query("SELECT * FROM accounts WHERE id = ?")
            .bind(id)
            .fetch_optional(self.pool())
            .await
            .map_err(db_err)?;
        Ok(row.as_ref().map(account_from_row))
    }

    pub async fn account_by_email(&self, email: &str) -> Result<Option<Account>> {
        let row = sqlx::query("SELECT * FROM accounts WHERE email = ? COLLATE NOCASE")
            .bind(email.trim())
            .fetch_optional(self.pool())
            .await
            .map_err(db_err)?;
        Ok(row.as_ref().map(account_from_row))
    }

    /// Insert a new account or update an existing one if the e-mail already
    /// exists. Used by the CSV/TSV importer.
    /// Mail.ru's old default CalDAV host never answered. Fix accounts created
    /// by older builds without touching custom Yandex/generic endpoints.
    pub async fn normalize_provider_endpoints(&self) -> Result<u64> {
        let caldav = sqlx::query(
            "UPDATE accounts SET caldav_url = 'https://calendar.mail.ru/' \
             WHERE provider = 'mailru' AND caldav_url IN \
             ('https://caldav.mail.ru', 'https://caldav.mail.ru/')",
        )
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        let carddav = sqlx::query(
            "UPDATE accounts SET carddav_url = 'https://carddav.mail.ru/' \
             WHERE provider = 'mailru' AND carddav_url = ''",
        )
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(caldav.rows_affected() + carddav.rows_affected())
    }

    pub async fn save_account(&self, draft: &AccountDraft) -> Result<Account> {
        let draft = normalize(draft.clone());
        if draft.email.is_empty() || !draft.email.contains('@') {
            return Err(CoreError::invalid(
                "Укажите корректный адрес электронной почты",
            ));
        }
        let provider = draft.provider.unwrap_or(Provider::Generic);
        let now = ts(Utc::now());
        let existing = self.account_by_email(&draft.email).await?;

        if let Some(existing) = existing {
            sqlx::query(
                "UPDATE accounts SET display_name = ?, provider = ?, enabled = ?, imap_host = ?, \
                 imap_port = ?, imap_security = ?, imap_username = ?, imap_auth = ?, \
                 webdav_url = ?, webdav_username = ?, files_mode = ?, caldav_url = ?, \
                 carddav_url = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&draft.display_name)
            .bind(provider.as_str())
            .bind(if draft.enabled { 1_i64 } else { 0_i64 })
            .bind(draft.imap.host.trim())
            .bind(draft.imap.port as i64)
            .bind(tls_str(draft.imap.security))
            .bind(&draft.imap.username)
            .bind(imap_auth_str(draft.imap.auth))
            .bind(draft.webdav.url.trim())
            .bind(&draft.webdav.username)
            .bind(files_mode_str(draft.files_mode))
            .bind(draft.caldav.url.trim())
            .bind(draft.carddav.url.trim())
            .bind(&now)
            .bind(existing.id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
            return self
                .get_account(existing.id)
                .await?
                .ok_or_else(|| CoreError::NotFound("Ящик".into()));
        }

        let result = sqlx::query(
            "INSERT INTO accounts (email, display_name, provider, enabled, imap_host, imap_port, \
             imap_security, imap_username, imap_auth, webdav_url, webdav_username, files_mode, \
             caldav_url, carddav_url, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&draft.email)
        .bind(&draft.display_name)
        .bind(provider.as_str())
        .bind(if draft.enabled { 1_i64 } else { 0_i64 })
        .bind(draft.imap.host.trim())
        .bind(draft.imap.port as i64)
        .bind(tls_str(draft.imap.security))
        .bind(&draft.imap.username)
        .bind(imap_auth_str(draft.imap.auth))
        .bind(draft.webdav.url.trim())
        .bind(&draft.webdav.username)
        .bind(files_mode_str(draft.files_mode))
        .bind(draft.caldav.url.trim())
        .bind(draft.carddav.url.trim())
        .bind(&now)
        .bind(&now)
        .execute(self.pool())
        .await
        .map_err(db_err)?;

        self.get_account(result.last_insert_rowid())
            .await?
            .ok_or_else(|| CoreError::internal("Не удалось прочитать созданный ящик"))
    }

    pub async fn delete_account(&self, id: AccountId) -> Result<()> {
        sqlx::query("DELETE FROM archive_fts WHERE account_id = ?")
            .bind(id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        sqlx::query("DELETE FROM accounts WHERE id = ?")
            .bind(id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn set_secret_ref(
        &self,
        account_id: AccountId,
        kind: SecretKind,
        backend: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO secret_refs (account_id, kind, backend, reference, updated_at) \
             VALUES (?, ?, ?, ?, ?) ON CONFLICT(account_id, kind) DO UPDATE SET \
             backend = excluded.backend, reference = excluded.reference, \
             updated_at = excluded.updated_at",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(backend)
        .bind(format!("account-{account_id}-{}", kind.as_str()))
        .bind(ts(Utc::now()))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn clear_secret_ref(&self, account_id: AccountId, kind: SecretKind) -> Result<()> {
        sqlx::query("DELETE FROM secret_refs WHERE account_id = ? AND kind = ?")
            .bind(account_id)
            .bind(kind.as_str())
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn secret_presence(&self, account_id: AccountId) -> Result<SecretPresence> {
        let rows = sqlx::query("SELECT kind FROM secret_refs WHERE account_id = ?")
            .bind(account_id)
            .fetch_all(self.pool())
            .await
            .map_err(db_err)?;
        let mut presence = SecretPresence::default();
        for row in rows {
            if let Some(kind) = SecretKind::parse(&row.get::<String, _>("kind")) {
                if let Some(data_kind) = match kind {
                    SecretKind::Mail => Some(DataKind::Mail),
                    SecretKind::Files => Some(DataKind::Files),
                    SecretKind::Contacts => Some(DataKind::Contacts),
                    SecretKind::Calendar => Some(DataKind::Calendar),
                    SecretKind::Smtp => None,
                    SecretKind::Archive => None,
                    SecretKind::S3 => None,
                    SecretKind::AppLock => None,
                    SecretKind::OAuthClient => None,
                } {
                    presence.set(data_kind, true);
                }
            }
        }
        Ok(presence)
    }

    pub async fn set_kind_status(
        &self,
        account_id: AccountId,
        kind: DataKind,
        state: KindState,
        error: Option<&str>,
        success_at: Option<chrono::DateTime<Utc>>,
        run_id: Option<&str>,
    ) -> Result<()> {
        let state_str = match state {
            KindState::NotConfigured => "not_configured",
            KindState::Never => "never",
            KindState::Ok => "ok",
            KindState::Error => "error",
            KindState::Running => "running",
            KindState::Cancelled => "cancelled",
        };
        sqlx::query(
            "INSERT INTO kind_status (account_id, kind, state, last_error, last_success_at, \
             last_run_id, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(account_id, kind) DO UPDATE SET state = excluded.state, \
             last_error = excluded.last_error, \
             last_success_at = COALESCE(excluded.last_success_at, kind_status.last_success_at), \
             last_run_id = excluded.last_run_id, updated_at = excluded.updated_at",
        )
        .bind(account_id)
        .bind(kind.as_str())
        .bind(state_str)
        .bind(error)
        .bind(success_at.map(ts))
        .bind(run_id)
        .bind(ts(Utc::now()))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn kind_statuses(&self, account_id: AccountId) -> Result<Vec<AccountStatus>> {
        let rows = sqlx::query(
            "SELECT kind, state, last_error, last_success_at, last_run_id FROM kind_status \
             WHERE account_id = ?",
        )
        .bind(account_id)
        .fetch_all(self.pool())
        .await
        .map_err(db_err)?;

        let mut statuses = Vec::new();
        for row in rows {
            let Some(kind) = DataKind::parse(&row.get::<String, _>("kind")) else {
                continue;
            };
            let state = match row.get::<String, _>("state").as_str() {
                "ok" => KindState::Ok,
                "error" => KindState::Error,
                "running" => KindState::Running,
                "cancelled" => KindState::Cancelled,
                "never" => KindState::Never,
                _ => KindState::NotConfigured,
            };
            statuses.push(AccountStatus {
                kind,
                state,
                last_error: row.get("last_error"),
                last_success_at: row
                    .get::<Option<String>, _>("last_success_at")
                    .as_deref()
                    .map(parse_ts),
                last_run_id: row.get("last_run_id"),
            });
        }
        statuses.sort_by_key(|status| status.kind);
        Ok(statuses)
    }

    pub async fn purge_account_archive_metadata(&self, account_id: AccountId) -> Result<()> {
        let _ = account_email(self, account_id).await?;
        sqlx::query("DELETE FROM archive_items WHERE account_id = ?")
            .bind(account_id)
            .execute(self.pool())
            .await
            .map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(email: &str) -> AccountDraft {
        let provider = Provider::detect(email);
        AccountDraft {
            email: email.into(),
            display_name: None,
            provider: Some(provider),
            enabled: true,
            imap: provider.default_imap(),
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: Default::default(),
        }
    }

    #[tokio::test]
    async fn account_crud_and_secret_presence() {
        let db = Database::open_memory().await.expect("db");
        let account = db
            .save_account(&draft("User@Yandex.RU"))
            .await
            .expect("save");
        assert_eq!(account.email, "User@Yandex.RU");
        assert_eq!(account.provider, Provider::Yandex);
        assert_eq!(account.imap.host, "imap.yandex.ru");

        db.set_secret_ref(account.id, SecretKind::Mail, "keyring")
            .await
            .expect("secret ref");
        let presence = db.secret_presence(account.id).await.expect("presence");
        assert!(presence.mail);
        assert!(!presence.calendar);

        let mut updated = draft("User@Yandex.RU");
        updated.display_name = Some("Test".into());
        updated.enabled = false;
        let updated = db.save_account(&updated).await.expect("update");
        assert_eq!(updated.id, account.id);
        assert_eq!(updated.display_name.as_deref(), Some("Test"));
        assert!(!updated.enabled);

        let all = db.list_accounts(false).await.expect("list");
        assert_eq!(all.len(), 1);
    }

    #[tokio::test]
    async fn invalid_email_is_rejected() {
        let db = Database::open_memory().await.expect("db");
        let mut value = draft("not-an-email");
        value.imap = ImapConfig::default();
        assert!(db.save_account(&value).await.is_err());
    }
}
