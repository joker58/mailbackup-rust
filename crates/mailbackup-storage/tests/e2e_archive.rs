//! End-to-end archive test: backup → snapshot → checksums → verify → restore read.
//!
//! It deliberately uses the same `ArchiveSink`, `SnapshotService`,
//! `VerifyService` and `ArchiveStore` as the desktop application.

use std::path::Path;

use mailbackup_core::{
    AccountDraft, ArchiveEntry, BackupSink, DataKind, EntryMeta, FilesMode, Provider, PutOutcome,
    SearchDocument, SecretInput,
};
use mailbackup_storage::{
    write_account_checksums, ArchiveSink, ArchiveStore, Database, SnapshotService, VerifyService,
};

const EML: &[u8] = b"From: sender@example.org\r\nTo: user@yandex.ru\r\nSubject: Hello\r\nMessage-ID: <hello@example.org>\r\n\r\nBody\r\n";

#[tokio::test]
async fn backup_verify_restore_roundtrip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(dir.path().join("app.db")).await.expect("db");
    let provider = Provider::Yandex;
    let account = db
        .save_account(&AccountDraft {
            email: "user@yandex.ru".into(),
            display_name: None,
            provider: Some(provider),
            enabled: true,
            imap: provider.default_imap(),
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: SecretInput::default(),
        })
        .await
        .expect("account");

    let archive = dir.path().join("archive");
    let retention = mailbackup_core::RetentionPolicy::default();
    let sink = ArchiveSink::new(
        db.clone(),
        archive.clone(),
        account.clone(),
        DataKind::Mail,
        retention.versions_to_keep() as u32,
    );
    sink.begin().await.expect("begin");
    let outcome = sink
        .put(
            ArchiveEntry {
                remote_id: "INBOX/1#42".into(),
                scope: "INBOX".into(),
                relative_path: "mail/INBOX/1_hello.eml".into(),
                revision: None,
                modified_at: None,
                size_bytes: Some(EML.len() as u64),
                meta: EntryMeta {
                    folder: Some("INBOX".into()),
                    uid: Some(1),
                    uid_validity: Some(42),
                    flags: vec!["\\Seen".into()],
                    subject: Some("Hello".into()),
                    message_id: Some("<hello@example.org>".into()),
                    ..Default::default()
                },
                search: SearchDocument {
                    subject: Some("Hello".into()),
                    from: Some("sender@example.org".into()),
                    to: Some("user@yandex.ru".into()),
                    body: Some("Body with contract".into()),
                    ..Default::default()
                },
            },
            Box::pin(std::io::Cursor::new(EML.to_vec())),
        )
        .await
        .expect("put");
    assert_eq!(outcome, PutOutcome::Written);
    sink.finish().await.expect("finish");
    let (mail_count, mail_bytes) = db.mail_stats(account.id).await.expect("mail stats");
    assert_eq!(mail_count, 1);
    assert_eq!(mail_bytes as usize, EML.len());
    let search = db
        .archive_search(&mailbackup_core::ArchiveQuery {
            account_id: account.id,
            kind: Some(DataKind::Mail),
            text: Some("contract".into()),
            ..Default::default()
        })
        .await
        .expect("search");
    assert_eq!(search.total, 1);
    assert_eq!(search.items[0].subject.as_deref(), Some("Hello"));
    assert_eq!(search.items[0].from.as_deref(), Some("sender@example.org"));
    let by_sender = db
        .archive_search(&mailbackup_core::ArchiveQuery {
            account_id: account.id,
            text: Some("sender@example.org".into()),
            ..Default::default()
        })
        .await
        .expect("search sender");
    assert_eq!(by_sender.total, 1);

    let checksums = write_account_checksums(&db, &archive, &account)
        .await
        .expect("checksums");
    assert!(checksums.exists());

    let snapshots = SnapshotService::new(db.clone(), archive.clone());
    let snapshot = snapshots
        .create(&account, Some("run-e2e"), &retention)
        .await
        .expect("snapshot");
    assert_eq!(snapshot.items_count, 1);
    assert!(archive.join(&snapshot.manifest_path).exists());

    let verifier = VerifyService::new(db.clone(), archive.clone());
    let report = verifier
        .run("verify-ok", &[account.id], false, None)
        .await
        .expect("verify");
    assert_eq!(report.checked, 1);
    assert_eq!(report.ok, 1);
    assert_eq!(report.corrupt, 0);

    let reader = ArchiveStore::new(db.clone(), archive.clone(), account.clone());
    let current = reader.items(None, &[DataKind::Mail]).await.expect("items");
    assert_eq!(current.len(), 1);
    let data = reader.read_item(&current[0]).await.expect("read");
    assert_eq!(data, EML);

    let from_snapshot = reader
        .items(Some(&snapshot.id), &[DataKind::Mail])
        .await
        .expect("snapshot items");
    assert_eq!(from_snapshot.len(), 1);
    assert_eq!(
        reader.read_item(&from_snapshot[0]).await.expect("read"),
        EML
    );

    // Corrupt the archive file on disk; verification must detect it and the
    // "download again" action must mark the item for repair.
    let path = archive
        .join(account.account_dir())
        .join("mail/INBOX/1_hello.eml");
    corrupt(&path).await;
    let report = verifier
        .run("verify-bad", &[account.id], false, None)
        .await
        .expect("verify corrupt");
    assert_eq!(report.corrupt, 1);
    assert_eq!(report.findings.len(), 1);
    assert_eq!(
        verifier
            .mark_for_redownload("verify-bad")
            .await
            .expect("redownload"),
        1
    );
    let repair = db
        .needs_repair(account.id, DataKind::Mail)
        .await
        .expect("repair");
    assert!(repair.iter().any(|id| id == "INBOX/1#42"));
}

async fn corrupt(path: &Path) {
    let mut bytes = tokio::fs::read(path).await.expect("read");
    let last = bytes.len() - 1;
    bytes[last] ^= 0x01;
    tokio::fs::write(path, bytes).await.expect("write");
}

#[tokio::test]
async fn compressed_archive_is_transparently_readable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(dir.path().join("app.db")).await.expect("db");
    let account = db
        .save_account(&AccountDraft {
            email: "compressed@example.org".into(),
            display_name: None,
            provider: Some(Provider::Generic),
            enabled: true,
            imap: Provider::Generic.default_imap(),
            webdav: Provider::Generic.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: Provider::Generic.default_caldav(),
            carddav: Provider::Generic.default_carddav(),
            secrets: SecretInput::default(),
        })
        .await
        .expect("account");
    let archive = dir.path().join("archive");
    let sink = ArchiveSink::new(
        db.clone(),
        archive.clone(),
        account.clone(),
        DataKind::Mail,
        0,
    )
    .with_compression(true);
    sink.begin().await.expect("begin");
    sink.put(
        ArchiveEntry {
            remote_id: "INBOX/1#7".into(),
            scope: "INBOX".into(),
            relative_path: "mail/INBOX/1_hello.eml".into(),
            revision: None,
            modified_at: None,
            size_bytes: Some(EML.len() as u64),
            meta: EntryMeta {
                folder: Some("INBOX".into()),
                uid: Some(1),
                ..Default::default()
            },
            search: SearchDocument {
                subject: Some("Hello".into()),
                body: Some("compressed body".into()),
                ..Default::default()
            },
        },
        Box::pin(std::io::Cursor::new(EML.to_vec())),
    )
    .await
    .expect("compressed put");
    let item = db
        .list_items(account.id, Some(DataKind::Mail), false)
        .await
        .expect("items")
        .remove(0);
    assert!(item.relative_path.ends_with(".eml.gz"));
    let bytes = mailbackup_storage::codec::read_archive_file(
        &archive.join(account.account_dir()),
        &item.relative_path,
        None,
    )
    .await
    .expect("read compressed");
    assert_eq!(bytes, EML);
}

#[tokio::test]
async fn encrypted_archive_is_transparently_readable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(dir.path().join("app.db")).await.expect("db");
    let account = db
        .save_account(&AccountDraft {
            email: "encrypted@example.org".into(),
            display_name: None,
            provider: Some(Provider::Generic),
            enabled: true,
            imap: Provider::Generic.default_imap(),
            webdav: Provider::Generic.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: Provider::Generic.default_caldav(),
            carddav: Provider::Generic.default_carddav(),
            secrets: SecretInput::default(),
        })
        .await
        .expect("account");
    let key = [7_u8; 32];
    let archive = dir.path().join("archive");
    let sink = ArchiveSink::new(
        db.clone(),
        archive.clone(),
        account.clone(),
        DataKind::Mail,
        0,
    )
    .with_compression(true)
    .with_encryption(Some(key));
    sink.begin().await.expect("begin");
    sink.put(
        ArchiveEntry {
            remote_id: "INBOX/1#9".into(),
            scope: "INBOX".into(),
            relative_path: "mail/INBOX/1_secret.eml".into(),
            revision: None,
            modified_at: None,
            size_bytes: Some(EML.len() as u64),
            meta: EntryMeta::default(),
            search: Default::default(),
        },
        Box::pin(std::io::Cursor::new(EML.to_vec())),
    )
    .await
    .expect("encrypted put");
    let item = db
        .list_items(account.id, Some(DataKind::Mail), false)
        .await
        .expect("items")
        .remove(0);
    assert!(item.relative_path.ends_with(".gz.enc"));
    let raw = tokio::fs::read(
        archive
            .join(account.account_dir())
            .join(&item.relative_path),
    )
    .await
    .expect("raw");
    assert_ne!(raw, EML);
    let bytes = mailbackup_storage::codec::read_archive_file(
        &archive.join(account.account_dir()),
        &item.relative_path,
        Some(&key),
    )
    .await
    .expect("read encrypted");
    assert_eq!(bytes, EML);
}

#[tokio::test]
async fn changed_disk_file_keeps_previous_version() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(dir.path().join("app.db")).await.expect("db");
    let provider = Provider::Yandex;
    let account = db
        .save_account(&AccountDraft {
            email: "files@yandex.ru".into(),
            display_name: None,
            provider: Some(provider),
            enabled: true,
            imap: provider.default_imap(),
            webdav: provider.default_webdav(),
            files_mode: FilesMode::WebDav,
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            secrets: SecretInput::default(),
        })
        .await
        .expect("account");
    let archive = dir.path().join("archive");
    let sink = ArchiveSink::new(
        db.clone(),
        archive.clone(),
        account.clone(),
        DataKind::Files,
        2,
    );
    sink.begin().await.expect("begin");

    let entry = |size: usize| ArchiveEntry {
        remote_id: "Documents/report.txt".into(),
        scope: "Documents".into(),
        relative_path: "files/Documents/report.txt".into(),
        revision: None,
        modified_at: None,
        size_bytes: Some(size as u64),
        meta: EntryMeta::default(),
        search: Default::default(),
    };
    sink.put(entry(3), Box::pin(std::io::Cursor::new(b"one".to_vec())))
        .await
        .expect("first");
    sink.put(entry(3), Box::pin(std::io::Cursor::new(b"two".to_vec())))
        .await
        .expect("second");
    sink.finish().await.expect("finish");

    let current = archive
        .join(account.account_dir())
        .join("files/Documents/report.txt");
    assert_eq!(tokio::fs::read(&current).await.expect("current"), b"two");
    let versions = archive.join(account.account_dir()).join("files/.versions");
    let version_dirs = std::fs::read_dir(&versions)
        .expect("versions")
        .filter_map(|entry| entry.ok())
        .collect::<Vec<_>>();
    assert_eq!(version_dirs.len(), 1);
    let version_file = version_dirs[0].path().join("Documents/report.txt");
    assert_eq!(
        tokio::fs::read(version_file).await.expect("version"),
        b"one"
    );
}
