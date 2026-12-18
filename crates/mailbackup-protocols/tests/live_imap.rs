//! Optional live IMAP login test. Ignored by default and never run in CI.
//!
//! ```text
//! MAILBACKUP_TEST_EMAIL=user@example.org \
//! MAILBACKUP_TEST_MAIL_PASSWORD=app-password \
//! MAILBACKUP_TEST_IMAP_HOST=imap.example.org \
//! cargo test -p mailbackup-protocols --test live_imap -- --ignored --nocapture
//! ```

use mailbackup_core::{Account, BackupSource, ImapConfig, Provider, SecretString, TlsMode};
use mailbackup_protocols::ImapSource;

#[tokio::test]
#[ignore = "requires real IMAP credentials in MAILBACKUP_TEST_* variables"]
async fn live_imap_login_and_noop() {
    let email = std::env::var("MAILBACKUP_TEST_EMAIL").expect("MAILBACKUP_TEST_EMAIL");
    let password =
        std::env::var("MAILBACKUP_TEST_MAIL_PASSWORD").expect("MAILBACKUP_TEST_MAIL_PASSWORD");
    let host = std::env::var("MAILBACKUP_TEST_IMAP_HOST").unwrap_or_else(|_| "imap.mail.ru".into());
    let port: u16 = std::env::var("MAILBACKUP_TEST_IMAP_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(993);
    let provider = Provider::detect(&email);
    let now = chrono::Utc::now();
    let account = Account {
        id: 0,
        email,
        display_name: None,
        provider,
        enabled: true,
        imap: ImapConfig {
            host,
            port,
            security: TlsMode::Implicit,
            username: None,
            auth: mailbackup_core::ImapAuth::Password,
        },
        webdav: provider.default_webdav(),
        files_mode: provider.default_files_mode(),
        caldav: provider.default_caldav(),
        carddav: provider.default_carddav(),
        created_at: now,
        updated_at: now,
    };
    let source = ImapSource::new(&account, SecretString::new(password));
    source.probe().await.expect("IMAP login + NOOP");
}
