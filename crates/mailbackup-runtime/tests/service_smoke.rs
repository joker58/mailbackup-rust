//! Runtime smoke tests: secret handling for the global SMTP key and a backup
//! run with an account that has no passwords configured (no network calls).

use std::time::Duration;

use mailbackup_core::{
    AccountDraft, FilesMode, Provider, RunStatus, RunTrigger, SecretKind, SecretsBackend,
};
use mailbackup_runtime::{AppPaths, AppService};
use mailbackup_storage::NewItem;

#[tokio::test]
async fn import_template_updates_existing_imap_and_password() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = AppService::open_with_backend(
        AppPaths::for_data_dir(dir.path().join("data")),
        Some(SecretsBackend::EncryptedFile),
    )
    .await
    .expect("service");
    let provider = Provider::Generic;
    let mut imap = provider.default_imap();
    imap.host = "old.example.org".into();
    imap.port = 993;
    let view = service
        .clone()
        .save_account(AccountDraft {
            email: "template@example.org".into(),
            display_name: Some("Existing name".into()),
            provider: Some(provider),
            enabled: false,
            imap,
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: Default::default(),
        })
        .await
        .expect("account");
    service
        .set_secret(
            view.account.id,
            SecretKind::Mail,
            Some("old-password".into()),
        )
        .await
        .expect("old secret");
    let report = service
        .import_accounts(
            "email;imap_host;imap_port;mail_password;files_password;contacts_password;calendar_password\n\
             template@example.org;new.example.org;143;new-password;;;\n",
        )
        .await
        .expect("import");
    assert_eq!(report.updated, 1);
    let updated = service.account(view.account.id).await.expect("view");
    assert_eq!(updated.account.imap.host, "new.example.org");
    assert_eq!(updated.account.imap.port, 143);
    assert_eq!(
        updated.account.imap.security,
        mailbackup_core::TlsMode::StartTls
    );
    assert_eq!(
        updated.account.display_name.as_deref(),
        Some("Existing name")
    );
    assert!(!updated.account.enabled);
    assert!(updated.secrets.mail);
}

#[tokio::test]
async fn app_lock_stores_hash_and_verifies_password() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = AppService::open_with_backend(
        AppPaths::for_data_dir(dir.path().join("data")),
        Some(SecretsBackend::EncryptedFile),
    )
    .await
    .expect("service");
    assert!(!service.app_lock_status().await);
    service
        .clone()
        .configure_app_lock(true, 5, Some("local-password".into()))
        .await
        .expect("enable lock");
    assert!(service.app_lock_status().await);
    assert!(service
        .verify_app_lock_password("local-password")
        .await
        .expect("verify"));
    assert!(!service
        .verify_app_lock_password("wrong")
        .await
        .expect("verify"));
    service
        .clone()
        .configure_app_lock(false, 5, None)
        .await
        .expect("disable lock");
    assert!(!service.app_lock_status().await);
}

#[tokio::test]
async fn configured_mail_without_password_is_not_reported_success() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = AppService::open_with_backend(
        AppPaths::for_data_dir(dir.path().join("data")),
        Some(SecretsBackend::EncryptedFile),
    )
    .await
    .expect("service");
    let provider = Provider::Generic;
    let mut imap = provider.default_imap();
    imap.host = "imap.example.org".into();
    imap.port = 993;
    let view = service
        .clone()
        .save_account(AccountDraft {
            email: "missing-password@example.org".into(),
            display_name: None,
            provider: Some(provider),
            enabled: true,
            imap,
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: Default::default(),
        })
        .await
        .expect("account");
    let run_id = service
        .clone()
        .start_backup(vec![view.account.id], RunTrigger::Manual)
        .await
        .expect("backup");
    let mut status = RunStatus::Running;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Ok(details) = service.run_details(&run_id).await {
            status = details.run.status;
            if status.is_finished() {
                break;
            }
        }
    }
    assert_eq!(status, RunStatus::Failed);
    let mail = service
        .account(view.account.id)
        .await
        .expect("view")
        .statuses
        .into_iter()
        .find(|status| status.kind == mailbackup_core::DataKind::Mail)
        .expect("mail status");
    assert_eq!(mail.state, mailbackup_core::KindState::Error);
    assert!(mail
        .last_error
        .as_deref()
        .unwrap_or("")
        .to_lowercase()
        .contains("пароль"));
}

#[tokio::test]
async fn missing_archive_folder_marks_items_for_redownload() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = AppService::open_with_backend(
        AppPaths::for_data_dir(dir.path().join("data")),
        Some(SecretsBackend::EncryptedFile),
    )
    .await
    .expect("service");
    let provider = Provider::Generic;
    let mut imap = provider.default_imap();
    imap.host = "imap.example.org".into();
    let view = service
        .clone()
        .save_account(AccountDraft {
            email: "lost-archive@example.org".into(),
            display_name: None,
            provider: Some(provider),
            enabled: true,
            imap,
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: Default::default(),
        })
        .await
        .expect("account");
    service
        .db
        .upsert_item(
            view.account.id,
            mailbackup_core::DataKind::Mail,
            &NewItem {
                remote_id: "INBOX/1#1".into(),
                scope: "INBOX".into(),
                relative_path: "mail/INBOX/1.eml".into(),
                sha256: "0".repeat(64),
                size_bytes: 10,
                revision: None,
                meta: Default::default(),
            },
        )
        .await
        .expect("item");
    let run_id = service
        .clone()
        .start_backup(vec![view.account.id], RunTrigger::Manual)
        .await
        .expect("backup");
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if service
            .run_details(&run_id)
            .await
            .map(|details| details.run.status.is_finished())
            .unwrap_or(false)
        {
            break;
        }
    }
    let item = service
        .db
        .item_by_remote(
            view.account.id,
            mailbackup_core::DataKind::Mail,
            "INBOX/1#1",
        )
        .await
        .expect("lookup")
        .expect("item exists");
    assert_eq!(item.status, mailbackup_core::ItemStatus::Missing);
}

#[tokio::test]
async fn smtp_secret_and_empty_backup_run() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = AppService::open_with_backend(
        AppPaths::for_data_dir(dir.path().join("data")),
        Some(SecretsBackend::EncryptedFile),
    )
    .await
    .expect("service");

    service
        .set_smtp_password(Some("smtp-secret".into()))
        .await
        .expect("set smtp");
    assert!(service
        .secret(0, SecretKind::Smtp)
        .await
        .expect("get smtp")
        .is_some());
    service.set_smtp_password(None).await.expect("clear smtp");
    assert!(service
        .secret(0, SecretKind::Smtp)
        .await
        .expect("get smtp")
        .is_none());

    let provider = Provider::Generic;
    let view = service
        .clone()
        .save_account(AccountDraft {
            email: "empty@example.org".into(),
            display_name: None,
            provider: Some(provider),
            enabled: true,
            imap: provider.default_imap(),
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: Default::default(),
        })
        .await
        .expect("account");
    assert!(!view.secrets.any());

    let run_id = service
        .clone()
        .start_backup(vec![view.account.id], RunTrigger::Manual)
        .await
        .expect("backup");
    let mut status = RunStatus::Running;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Ok(details) = service.run_details(&run_id).await {
            status = details.run.status;
            if status.is_finished() {
                break;
            }
        }
    }
    assert_eq!(status, RunStatus::Success);
    let details = service.run_details(&run_id).await.expect("details");
    assert_eq!(details.accounts.len(), 1);
    assert!(details
        .accounts
        .iter()
        .all(|account| account.status == RunStatus::Success));
    let refreshed = service.account(view.account.id).await.expect("view");
    assert!(refreshed
        .statuses
        .iter()
        .all(|status| status.state == mailbackup_core::KindState::NotConfigured));
}
