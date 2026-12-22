use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::secret::SecretKind;

pub type AccountId = i64;

/// The four kinds of data the application can back up independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum DataKind {
    Mail,
    Files,
    Contacts,
    Calendar,
}

impl DataKind {
    pub const ALL: [DataKind; 4] = [
        DataKind::Mail,
        DataKind::Files,
        DataKind::Contacts,
        DataKind::Calendar,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            DataKind::Mail => "mail",
            DataKind::Files => "files",
            DataKind::Contacts => "contacts",
            DataKind::Calendar => "calendar",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "mail" | "email" | "почта" => Some(DataKind::Mail),
            "files" | "disk" | "файлы" => Some(DataKind::Files),
            "contacts" | "carddav" | "контакты" => Some(DataKind::Contacts),
            "calendar" | "caldav" | "календарь" => Some(DataKind::Calendar),
            _ => None,
        }
    }

    pub fn secret_kind(self) -> SecretKind {
        match self {
            DataKind::Mail => SecretKind::Mail,
            DataKind::Files => SecretKind::Files,
            DataKind::Contacts => SecretKind::Contacts,
            DataKind::Calendar => SecretKind::Calendar,
        }
    }

    /// Archive sub-directory for this kind.
    pub fn archive_dir(self) -> &'static str {
        match self {
            DataKind::Mail => "mail",
            DataKind::Files => "files",
            DataKind::Contacts => "contacts",
            DataKind::Calendar => "calendar",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Yandex,
    #[serde(rename = "mailru")]
    MailRu,
    Gmail,
    Outlook,
    Yahoo,
    ICloud,
    Gmx,
    WebDe,
    TOnline,
    Freenet,
    Posteo,
    MailboxOrg,
    OneAndOne,
    Sapo,
    Clix,
    Netcabo,
    Terra,
    Movistar,
    Orange,
    Zoho,
    Generic,
}

impl Default for Provider {
    fn default() -> Self {
        Provider::Generic
    }
}

impl Provider {
    pub fn detect(email: &str) -> Self {
        let domain = email
            .rsplit_once('@')
            .map(|(_, domain)| domain.trim().to_ascii_lowercase())
            .unwrap_or_default();
        match domain.as_str() {
            "yandex.ru" | "yandex.com" | "yandex.by" | "yandex.kz" | "yandex.ua" | "ya.ru" => {
                Provider::Yandex
            }
            "mail.ru" | "internet.ru" | "bk.ru" | "list.ru" | "inbox.ru" => Provider::MailRu,
            "gmail.com" | "googlemail.com" => Provider::Gmail,
            "outlook.com" | "hotmail.com" | "live.com" | "msn.com" => Provider::Outlook,
            "yahoo.com" | "yahoo.co.uk" | "yahoo.es" | "yahoo.de" | "yahoo.com.br" | "yahoo.pt"
            | "ymail.com" => Provider::Yahoo,
            "icloud.com" | "me.com" | "mac.com" => Provider::ICloud,
            "gmx.de" | "gmx.net" | "gmx.at" | "gmx.ch" => Provider::Gmx,
            "web.de" => Provider::WebDe,
            "t-online.de" => Provider::TOnline,
            "freenet.de" => Provider::Freenet,
            "posteo.de" | "posteo.net" => Provider::Posteo,
            "mailbox.org" => Provider::MailboxOrg,
            "1und1.de" | "1and1.com" => Provider::OneAndOne,
            "sapo.pt" => Provider::Sapo,
            "clix.pt" | "mail.pt" => Provider::Clix,
            "netcabo.pt" => Provider::Netcabo,
            "terra.es" | "terra.com" => Provider::Terra,
            "movistar.es" => Provider::Movistar,
            "orange.es" => Provider::Orange,
            "zoho.com" | "zohomail.com" => Provider::Zoho,
            _ => Provider::Generic,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Yandex => "yandex",
            Provider::MailRu => "mailru",
            Provider::Gmail => "gmail",
            Provider::Outlook => "outlook",
            Provider::Yahoo => "yahoo",
            Provider::ICloud => "icloud",
            Provider::Gmx => "gmx",
            Provider::WebDe => "webde",
            Provider::TOnline => "tonline",
            Provider::Freenet => "freenet",
            Provider::Posteo => "posteo",
            Provider::MailboxOrg => "mailboxorg",
            Provider::OneAndOne => "oneandone",
            Provider::Sapo => "sapo",
            Provider::Clix => "clix",
            Provider::Netcabo => "netcabo",
            Provider::Terra => "terra",
            Provider::Movistar => "movistar",
            Provider::Orange => "orange",
            Provider::Zoho => "zoho",
            Provider::Generic => "generic",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "yandex" | "яндекс" => Provider::Yandex,
            "mailru" | "mail.ru" | "mail" => Provider::MailRu,
            "gmail" | "google" => Provider::Gmail,
            "outlook" | "microsoft" | "office365" => Provider::Outlook,
            "yahoo" => Provider::Yahoo,
            "icloud" | "apple" => Provider::ICloud,
            "gmx" => Provider::Gmx,
            "webde" | "web.de" => Provider::WebDe,
            "tonline" | "t-online" => Provider::TOnline,
            "freenet" => Provider::Freenet,
            "posteo" => Provider::Posteo,
            "mailboxorg" | "mailbox.org" => Provider::MailboxOrg,
            "oneandone" | "1und1" | "1and1" => Provider::OneAndOne,
            "sapo" => Provider::Sapo,
            "clix" => Provider::Clix,
            "netcabo" => Provider::Netcabo,
            "terra" => Provider::Terra,
            "movistar" => Provider::Movistar,
            "orange" => Provider::Orange,
            "zoho" => Provider::Zoho,
            _ => Provider::Generic,
        }
    }

    /// Default IMAP endpoint for well-known mail services.
    pub fn default_imap(self) -> ImapConfig {
        let (host, port, security) = match self {
            Provider::Yandex => ("imap.yandex.ru", 993, TlsMode::Implicit),
            Provider::MailRu => ("imap.mail.ru", 993, TlsMode::Implicit),
            Provider::Gmail => ("imap.gmail.com", 993, TlsMode::Implicit),
            Provider::Outlook => ("outlook.office365.com", 993, TlsMode::Implicit),
            Provider::Yahoo => ("imap.mail.yahoo.com", 993, TlsMode::Implicit),
            Provider::ICloud => ("imap.mail.me.com", 993, TlsMode::Implicit),
            Provider::Gmx => ("imap.gmx.net", 993, TlsMode::Implicit),
            Provider::WebDe => ("imap.web.de", 993, TlsMode::Implicit),
            Provider::TOnline => ("secureimap.t-online.de", 993, TlsMode::Implicit),
            Provider::Freenet => ("mx.freenet.de", 993, TlsMode::Implicit),
            Provider::Posteo => ("imap.posteo.de", 993, TlsMode::Implicit),
            Provider::MailboxOrg => ("imap.mailbox.org", 993, TlsMode::Implicit),
            Provider::OneAndOne => ("imap.1und1.de", 993, TlsMode::Implicit),
            Provider::Sapo => ("imap.sapo.pt", 993, TlsMode::Implicit),
            Provider::Clix => ("imap.clix.pt", 143, TlsMode::StartTls),
            Provider::Netcabo => ("imap.netcabo.pt", 993, TlsMode::Implicit),
            Provider::Terra => ("imap4.terra.es", 143, TlsMode::StartTls),
            Provider::Movistar => ("imap.movistar.es", 143, TlsMode::StartTls),
            Provider::Orange => ("imap.orange.es", 993, TlsMode::Implicit),
            Provider::Zoho => ("imap.zoho.com", 993, TlsMode::Implicit),
            Provider::Generic => ("", 993, TlsMode::Implicit),
        };
        ImapConfig {
            host: host.into(),
            port,
            security,
            username: None,
            auth: ImapAuth::Password,
        }
    }

    pub fn default_webdav(self) -> WebDavConfig {
        match self {
            Provider::Yandex => WebDavConfig {
                url: "https://webdav.yandex.ru/".into(),
                username: None,
            },
            Provider::MailRu => WebDavConfig {
                url: "https://webdav.cloud.mail.ru/".into(),
                username: None,
            },
            _ => WebDavConfig::default(),
        }
    }

    pub fn default_caldav(self) -> DavConfig {
        match self {
            Provider::Yandex => DavConfig {
                url: "https://caldav.yandex.ru/".into(),
            },
            Provider::MailRu => DavConfig {
                url: "https://calendar.mail.ru/".into(),
            },
            _ => DavConfig::default(),
        }
    }

    pub fn default_carddav(self) -> DavConfig {
        match self {
            Provider::Yandex => DavConfig {
                url: "https://carddav.yandex.ru/".into(),
            },
            Provider::MailRu => DavConfig {
                url: "https://carddav.mail.ru/".into(),
            },
            _ => DavConfig::default(),
        }
    }

    /// Yandex Disk has both WebDAV and a REST API. WebDAV is the generic
    /// default; the REST mode is useful when the user has an OAuth token.
    pub fn default_files_mode(self) -> FilesMode {
        FilesMode::WebDav
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlsMode {
    Implicit,
    StartTls,
    Plain,
}

impl Default for TlsMode {
    fn default() -> Self {
        TlsMode::Implicit
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilesMode {
    WebDav,
    YandexRest,
}

impl Default for FilesMode {
    fn default() -> Self {
        FilesMode::WebDav
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImapAuth {
    Password,
    #[serde(rename = "oauth2", alias = "o_auth2")]
    OAuth2,
}

impl Default for ImapAuth {
    fn default() -> Self {
        ImapAuth::Password
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImapConfig {
    pub host: String,
    pub port: u16,
    pub security: TlsMode,
    /// Defaults to the account e-mail address when empty.
    pub username: Option<String>,
    /// `password` stores an app password in the mail secret slot. `oauth2`
    /// stores a refresh token there and exchanges it for an access token
    /// before opening IMAP (currently Google/Gmail only).
    #[serde(default)]
    pub auth: ImapAuth,
}

impl Default for ImapConfig {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 993,
            security: TlsMode::Implicit,
            username: None,
            auth: ImapAuth::Password,
        }
    }
}

impl ImapConfig {
    pub fn is_configured(&self) -> bool {
        !self.host.trim().is_empty() && self.port > 0
    }

    pub fn username_for<'a>(&'a self, email: &'a str) -> &'a str {
        self.username
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(email)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebDavConfig {
    pub url: String,
    pub username: Option<String>,
}

impl Default for WebDavConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            username: None,
        }
    }
}

impl WebDavConfig {
    pub fn is_configured(&self) -> bool {
        !self.url.trim().is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DavConfig {
    pub url: String,
}

impl DavConfig {
    pub fn is_configured(&self) -> bool {
        !self.url.trim().is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: AccountId,
    pub email: String,
    pub display_name: Option<String>,
    pub provider: Provider,
    pub enabled: bool,
    pub imap: ImapConfig,
    pub webdav: WebDavConfig,
    pub files_mode: FilesMode,
    pub caldav: DavConfig,
    pub carddav: DavConfig,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Account {
    pub fn template(email: impl Into<String>) -> Self {
        let email = email.into();
        let provider = Provider::detect(&email);
        let now = Utc::now();
        Self {
            id: 0,
            display_name: None,
            provider,
            enabled: true,
            imap: provider.default_imap(),
            webdav: provider.default_webdav(),
            files_mode: provider.default_files_mode(),
            caldav: provider.default_caldav(),
            carddav: provider.default_carddav(),
            email,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn normalized_email(&self) -> String {
        self.email.trim().to_ascii_lowercase()
    }

    pub fn account_dir(&self) -> String {
        crate::slug::account_dir_name(&self.email)
    }

    pub fn imap_username(&self) -> &str {
        self.imap.username_for(&self.email)
    }

    pub fn webdav_username(&self) -> &str {
        self.webdav
            .username
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(&self.email)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDraft {
    pub email: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub provider: Option<Provider>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub imap: ImapConfig,
    pub webdav: WebDavConfig,
    #[serde(default)]
    pub files_mode: FilesMode,
    pub caldav: DavConfig,
    pub carddav: DavConfig,
    #[serde(default)]
    pub secrets: SecretInput,
}

fn default_true() -> bool {
    true
}

/// Passwords entered in the UI. They are written straight to the secret store
/// and are never persisted in SQLite or written to logs.
#[derive(Clone, Default, Deserialize)]
pub struct SecretInput {
    #[serde(default)]
    pub mail: Option<String>,
    #[serde(default)]
    pub files: Option<String>,
    #[serde(default)]
    pub contacts: Option<String>,
    #[serde(default)]
    pub calendar: Option<String>,
}

impl std::fmt::Debug for SecretInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretInput")
            .field("mail", &self.mail.as_ref().map(|_| "***"))
            .field("files", &self.files.as_ref().map(|_| "***"))
            .field("contacts", &self.contacts.as_ref().map(|_| "***"))
            .field("calendar", &self.calendar.as_ref().map(|_| "***"))
            .finish()
    }
}

impl SecretInput {
    pub fn for_kind(&self, kind: DataKind) -> Option<&str> {
        match kind {
            DataKind::Mail => self.mail.as_deref(),
            DataKind::Files => self.files.as_deref(),
            DataKind::Contacts => self.contacts.as_deref(),
            DataKind::Calendar => self.calendar.as_deref(),
        }
        .map(str::trim)
        .filter(|value| !value.is_empty())
    }

    pub fn is_empty(&self) -> bool {
        DataKind::ALL
            .iter()
            .all(|kind| self.for_kind(*kind).is_none())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SecretPresence {
    pub mail: bool,
    pub files: bool,
    pub contacts: bool,
    pub calendar: bool,
}

impl SecretPresence {
    pub fn has(&self, kind: DataKind) -> bool {
        match kind {
            DataKind::Mail => self.mail,
            DataKind::Files => self.files,
            DataKind::Contacts => self.contacts,
            DataKind::Calendar => self.calendar,
        }
    }

    pub fn set(&mut self, kind: DataKind, value: bool) {
        match kind {
            DataKind::Mail => self.mail = value,
            DataKind::Files => self.files = value,
            DataKind::Contacts => self.contacts = value,
            DataKind::Calendar => self.calendar = value,
        }
    }

    pub fn any(&self) -> bool {
        self.mail || self.files || self.contacts || self.calendar
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum KindState {
    NotConfigured,
    Never,
    Ok,
    Error,
    Running,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStatus {
    pub kind: DataKind,
    pub state: KindState,
    pub last_error: Option<String>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_run_id: Option<String>,
}

impl AccountStatus {
    pub fn not_configured(kind: DataKind) -> Self {
        Self {
            kind,
            state: KindState::NotConfigured,
            last_error: None,
            last_success_at: None,
            last_run_id: None,
        }
    }

    pub fn never(kind: DataKind) -> Self {
        Self {
            kind,
            state: KindState::Never,
            last_error: None,
            last_success_at: None,
            last_run_id: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailStats {
    pub count: i64,
    pub bytes: i64,
    pub last_backup_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub account: Account,
    pub secrets: SecretPresence,
    pub statuses: Vec<AccountStatus>,
    pub mail: MailStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunTrigger {
    Manual,
    Schedule,
    Cli,
    Restore,
    Verify,
}

impl RunTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            RunTrigger::Manual => "manual",
            RunTrigger::Schedule => "schedule",
            RunTrigger::Cli => "cli",
            RunTrigger::Restore => "restore",
            RunTrigger::Verify => "verify",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "schedule" => RunTrigger::Schedule,
            "cli" => RunTrigger::Cli,
            "restore" => RunTrigger::Restore,
            "verify" => RunTrigger::Verify,
            _ => RunTrigger::Manual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Running,
    Success,
    Partial,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Running => "running",
            RunStatus::Success => "success",
            RunStatus::Partial => "partial",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "success" => RunStatus::Success,
            "partial" => RunStatus::Partial,
            "failed" => RunStatus::Failed,
            "cancelled" => RunStatus::Cancelled,
            _ => RunStatus::Running,
        }
    }

    pub fn is_finished(self) -> bool {
        !matches!(self, RunStatus::Running)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunStats {
    #[serde(default)]
    pub mail_items: u64,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub contacts: u64,
    #[serde(default)]
    pub calendar: u64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub skipped: u64,
    #[serde(default)]
    pub errors: u64,
}

impl RunStats {
    pub fn add(&mut self, kind: DataKind, added: u64, bytes: u64, skipped: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
        self.skipped = self.skipped.saturating_add(skipped);
        match kind {
            DataKind::Mail => self.mail_items = self.mail_items.saturating_add(added),
            DataKind::Files => self.files = self.files.saturating_add(added),
            DataKind::Contacts => self.contacts = self.contacts.saturating_add(added),
            DataKind::Calendar => self.calendar = self.calendar.saturating_add(added),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRun {
    pub id: String,
    pub trigger: RunTrigger,
    pub status: RunStatus,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub accounts_total: i64,
    pub accounts_done: i64,
    pub accounts_failed: i64,
    pub error: Option<String>,
    pub stats: Option<RunStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunAccount {
    pub run_id: String,
    pub account_id: AccountId,
    pub email: String,
    pub status: RunStatus,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub stats: Option<RunStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunDetails {
    pub run: BackupRun,
    pub accounts: Vec<RunAccount>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemStatus {
    Present,
    DeletedRemote,
    Corrupt,
    Missing,
}

impl ItemStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemStatus::Present => "present",
            ItemStatus::DeletedRemote => "deleted_remote",
            ItemStatus::Corrupt => "corrupt",
            ItemStatus::Missing => "missing",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "deleted_remote" => ItemStatus::DeletedRemote,
            "corrupt" => ItemStatus::Corrupt,
            "missing" => ItemStatus::Missing,
            _ => ItemStatus::Present,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchDocument {
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub sent_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub has_attachments: bool,
}

/// Protocol-neutral metadata stored both in SQLite (`meta_json`) and in
/// snapshot manifests. Keeping it in the archive makes restore possible even
/// without the application database.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EntryMeta {
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub uid: Option<u32>,
    #[serde(default)]
    pub uid_validity: Option<u32>,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub message_id: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub calendar_name: Option<String>,
    #[serde(default)]
    pub addressbook_name: Option<String>,
    /// Gmail's account-wide immutable message id (`X-GM-MSGID`). It is stable
    /// across INBOX, labels, All Mail and other Gmail folders, unlike IMAP UIDs.
    #[serde(default)]
    pub gmail_msgid: Option<u64>,
    /// Folders/labels in which this message was seen. For Gmail only one
    /// canonical copy is stored; other folders are recorded here instead of
    /// creating duplicate archive items.
    #[serde(default)]
    pub folders: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionRule {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub account_id: Option<AccountId>,
    #[serde(default)]
    pub kind: Option<DataKind>,
    #[serde(default)]
    pub folder: Option<String>,
    /// `None` means "never delete"; `Some(days)` applies after that grace period.
    #[serde(default)]
    pub deleted_remote_days: Option<u32>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveItem {
    pub id: i64,
    pub account_id: AccountId,
    pub kind: DataKind,
    pub remote_id: String,
    pub scope: String,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub revision: Option<String>,
    pub meta: EntryMeta,
    pub status: ItemStatus,
    pub legal_hold: bool,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub verified_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveQuery {
    pub account_id: AccountId,
    #[serde(default)]
    pub kind: Option<DataKind>,
    #[serde(default)]
    pub folder: Option<String>,
    /// Full-text query over subject/from/to/body.
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub date_from: Option<String>,
    #[serde(default)]
    pub date_to: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    /// date_desc (default), date_asc, size_desc, size_asc, subject_asc,
    /// subject_desc, sender_asc, sender_desc.
    #[serde(default)]
    pub sort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveItemSummary {
    pub id: i64,
    pub kind: DataKind,
    pub remote_id: String,
    pub scope: String,
    pub relative_path: String,
    pub subject: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    pub size_bytes: i64,
    pub has_attachments: bool,
    pub preview: Option<String>,
    pub legal_hold: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveSearchPage {
    pub total: i64,
    pub items: Vec<ArchiveItemSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveFolderSummary {
    pub scope: String,
    pub count: i64,
    pub bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveAttachment {
    pub index: usize,
    pub name: String,
    pub content_type: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveMessageDetail {
    pub item: ArchiveItemSummary,
    pub subject: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub date: Option<DateTime<Utc>>,
    pub text: Option<String>,
    pub html: Option<String>,
    pub attachments: Vec<ArchiveAttachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveExportRequest {
    pub account_id: AccountId,
    pub remote_ids: Vec<String>,
    /// `eml`, `mbox`, `vcf`, `ics` or `raw`.
    pub format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveExport {
    pub filename: String,
    pub mime: String,
    pub base64: String,
}

/// One item to restore, produced either from the live archive index or from a
/// snapshot manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreItem {
    pub account_id: AccountId,
    pub kind: DataKind,
    pub remote_id: String,
    pub scope: String,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub meta: EntryMeta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Default for Theme {
    fn default() -> Self {
        Theme::System
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    System,
    Ru,
    En,
    Pt,
    Es,
    De,
}

impl Default for Locale {
    fn default() -> Self {
        Locale::System
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretsBackend {
    Auto,
    OsKeyring,
    EncryptedFile,
}

impl Default for SecretsBackend {
    fn default() -> Self {
        // A headless service cannot read the interactive user's OS keyring.
        // The encrypted vault lives next to the database and works for both
        // the GUI and MailBackupService under a dedicated account.
        SecretsBackend::EncryptedFile
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmtpTls {
    StartTls,
    Implicit,
    None,
}

impl Default for SmtpTls {
    fn default() -> Self {
        SmtpTls::StartTls
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyMode {
    Never,
    Always,
    Errors,
}

impl Default for NotifyMode {
    fn default() -> Self {
        NotifyMode::Errors
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmtpConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_smtps_port")]
    pub port: u16,
    #[serde(default)]
    pub tls: SmtpTls,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub from: String,
    #[serde(default = "default_recipient")]
    pub to: String,
    #[serde(default)]
    pub notify: NotifyMode,
}

fn default_smtps_port() -> u16 {
    465
}

fn default_recipient() -> String {
    String::new()
}

impl Default for SmtpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: default_smtps_port(),
            tls: SmtpTls::StartTls,
            username: String::new(),
            from: String::new(),
            to: String::new(),
            notify: NotifyMode::Errors,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleMode {
    Daily,
    Weekly,
    Monthly,
    EveryHours,
}

impl Default for ScheduleMode {
    fn default() -> Self {
        ScheduleMode::Daily
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSpec {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub mode: ScheduleMode,
    /// Local wall-clock time in `HH:MM` form (daily/weekly/monthly).
    #[serde(default = "default_schedule_time")]
    pub time: String,
    /// ISO weekday numbers, Monday = 1 … Sunday = 7.
    #[serde(default)]
    pub weekdays: Vec<u8>,
    #[serde(default = "default_month_day")]
    pub day_of_month: u8,
    #[serde(default = "default_every_hours")]
    pub every_hours: u32,
    /// Installs a system-level task (Task Scheduler / launchd / systemd) that
    /// can run the CLI without the GUI being open. Needs explicit user consent.
    #[serde(default)]
    pub run_when_logged_out: bool,
}

fn default_schedule_time() -> String {
    "03:00".into()
}

fn default_month_day() -> u8 {
    1
}

fn default_every_hours() -> u32 {
    6
}

impl Default for ScheduleSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: ScheduleMode::Daily,
            time: default_schedule_time(),
            weekdays: vec![],
            day_of_month: 1,
            every_hours: 6,
            run_when_logged_out: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct S3Config {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub access_key: String,
    /// MinIO/Ceph and most self-hosted gateways need path-style requests.
    #[serde(default)]
    pub path_style: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub archive_dir: PathBuf,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub locale: Locale,
    #[serde(default = "default_parallel")]
    pub max_parallel_accounts: u8,
    #[serde(default)]
    pub schedule: ScheduleSpec,
    #[serde(default)]
    pub smtp: SmtpConfig,
    #[serde(default)]
    pub retention: crate::policy::RetentionPolicy,
    #[serde(default)]
    pub verify_files: bool,
    /// Store new archive files gzip-compressed (`.eml.gz`, `.vcf.gz`, …).
    /// Existing plain files remain readable; restore/preview decode on read.
    #[serde(default)]
    pub compress_archive: bool,
    /// Encrypt new archive files with a key kept in the OS keychain.
    #[serde(default)]
    pub encrypt_archive: bool,
    #[serde(default)]
    pub s3: S3Config,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default)]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub secrets_backend: SecretsBackend,
    /// Public OAuth client ID (Google "Desktop app" client). The matching
    /// client secret is kept in the secret store, never in SQLite.
    #[serde(default)]
    pub oauth_client_id: String,
    /// Require a local application password after startup and idle timeout.
    #[serde(default)]
    pub lock_enabled: bool,
    #[serde(default = "default_lock_timeout")]
    pub lock_timeout_minutes: u32,
}

fn default_lock_timeout() -> u32 {
    5
}

fn default_parallel() -> u8 {
    2
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            archive_dir: PathBuf::new(),
            theme: Theme::System,
            locale: Locale::System,
            max_parallel_accounts: 2,
            schedule: ScheduleSpec::default(),
            smtp: SmtpConfig::default(),
            retention: crate::policy::RetentionPolicy::default(),
            verify_files: false,
            compress_archive: false,
            encrypt_archive: false,
            s3: S3Config::default(),
            autostart: false,
            minimize_to_tray: false,
            secrets_backend: SecretsBackend::EncryptedFile,
            oauth_client_id: String::new(),
            lock_enabled: false,
            lock_timeout_minutes: 5,
        }
    }
}

impl Settings {
    pub fn validated_parallelism(&self) -> usize {
        self.max_parallel_accounts.clamp(1, 8) as usize
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreRequest {
    pub source_account_id: AccountId,
    #[serde(default)]
    pub snapshot_id: Option<String>,
    /// When non-empty, only these archive items are restored. The archive
    /// browser uses this for selective restore.
    #[serde(default)]
    pub remote_ids: Vec<String>,
    pub target_email: String,
    #[serde(default)]
    pub target_provider: Option<Provider>,
    #[serde(default)]
    pub target_imap: Option<ImapConfig>,
    #[serde(default)]
    pub target_webdav: Option<WebDavConfig>,
    #[serde(default)]
    pub target_caldav: Option<DavConfig>,
    #[serde(default)]
    pub target_carddav: Option<DavConfig>,
    #[serde(default)]
    pub kinds: Vec<DataKind>,
    #[serde(default)]
    pub secrets: SecretInput,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreJob {
    pub id: String,
    pub source_account_id: AccountId,
    pub snapshot_id: Option<String>,
    pub target_email: String,
    pub status: RunStatus,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub total_items: i64,
    pub done_items: i64,
    pub failed_items: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub account_id: AccountId,
    pub run_id: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Path relative to the archive root.
    pub manifest_path: String,
    pub items_count: i64,
    pub total_bytes: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingStatus {
    Ok,
    Corrupt,
    Missing,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyFinding {
    pub account_id: AccountId,
    pub email: String,
    pub kind: DataKind,
    pub relative_path: String,
    pub expected_sha256: String,
    pub actual_sha256: Option<String>,
    pub status: FindingStatus,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub id: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub include_files: bool,
    pub checked: i64,
    pub ok: i64,
    pub corrupt: i64,
    pub missing: i64,
    pub skipped: i64,
    pub findings: Vec<VerifyFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: PathBuf,
    pub archive_dir: PathBuf,
    pub os: String,
    pub secret_backend: String,
    #[serde(default)]
    pub portable: bool,
    /// BCP-47 tag reported by the operating system (e.g. `de-DE`).
    #[serde(default)]
    pub system_locale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub kind: DataKind,
    pub ok: bool,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_provider_by_domain() {
        assert_eq!(Provider::detect("a@yandex.ru"), Provider::Yandex);
        assert_eq!(Provider::detect("a@mail.ru"), Provider::MailRu);
        assert_eq!(Provider::detect("a@gmail.com"), Provider::Gmail);
        assert_eq!(Provider::detect("a@outlook.com"), Provider::Outlook);
        assert_eq!(Provider::detect("a@gmx.de"), Provider::Gmx);
        assert_eq!(Provider::detect("a@sapo.pt"), Provider::Sapo);
        assert_eq!(Provider::detect("a@terra.es"), Provider::Terra);
        assert_eq!(Provider::detect("a@example.org"), Provider::Generic);
    }

    #[test]
    fn imap_auth_uses_oauth2_wire_name() {
        let config = ImapConfig {
            auth: ImapAuth::OAuth2,
            ..Default::default()
        };
        let json = serde_json::to_string(&config).expect("serialize");
        assert!(json.contains("\"auth\":\"oauth2\""), "{json}");
        let parsed: ImapConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.auth, ImapAuth::OAuth2);
    }

    #[test]
    fn data_kind_roundtrip() {
        for kind in DataKind::ALL {
            assert_eq!(DataKind::parse(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn secret_input_filters_blank_values() {
        let input = SecretInput {
            mail: Some("  ".into()),
            files: Some(" secret ".into()),
            ..Default::default()
        };
        assert_eq!(input.for_kind(DataKind::Mail), None);
        assert_eq!(input.for_kind(DataKind::Files), Some("secret"));
    }
}
