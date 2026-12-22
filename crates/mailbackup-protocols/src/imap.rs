use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex as StdMutex};

use async_trait::async_trait;
use chrono::{DateTime, FixedOffset, Utc};
use mail_parser::MessageParser;
use native_tls::TlsConnector;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex};
use tokio_util::sync::CancellationToken;

use mailbackup_core::{
    gmail_folder_priority, mail_path, Account, ArchiveEntry, BackupSource, CoreError, DataKind,
    EntryMeta, GmailDedupeIndex, ImapAuth, ImapConfig, ProgressEvent, ProgressPhase, Provider,
    PutOutcome, RestoreOutcome, RestoreTarget, Result, SearchDocument, SecretString, SyncContext,
    SyncReport, TlsMode,
};

type TlsSession = imap::Session<native_tls::TlsStream<std::net::TcpStream>>;

/// How often a server without CONDSTORE gets a full flag-only pass over
/// already archived messages. New mail is always downloaded on every run.
const FULL_FLAG_REFRESH_INTERVAL_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct MailCursor {
    #[serde(default)]
    last_uid: u32,
    #[serde(default)]
    uidvalidity: u32,
    /// Highest mod-sequence observed for this folder (RFC 7162 CONDSTORE).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modseq: Option<u64>,
    /// Unix timestamp of the last successful check of old-message flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flags_checked_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FlagRefreshPlan {
    /// Ask only for messages whose flags changed since this mod-sequence.
    Condstore {
        since: u64,
    },
    /// Server has no CONDSTORE: refresh old flags, at most once per interval.
    Full,
    /// Legacy cursor or first CONDSTORE use: start a new baseline without
    /// spending an entire run re-fetching every old message.
    Baseline {
        modseq: Option<u64>,
        checked_at: i64,
    },
    Skip,
}

fn plan_flag_refresh(
    cursor: &MailCursor,
    highest_modseq: Option<u64>,
    now: i64,
) -> FlagRefreshPlan {
    match (highest_modseq, cursor.modseq) {
        (Some(highest), Some(since)) if since <= highest => FlagRefreshPlan::Condstore { since },
        (Some(highest), _) => FlagRefreshPlan::Baseline {
            modseq: Some(highest),
            checked_at: now,
        },
        (None, _) => match cursor.flags_checked_at {
            Some(checked) if now.saturating_sub(checked) >= FULL_FLAG_REFRESH_INTERVAL_SECS => {
                FlagRefreshPlan::Full
            }
            Some(_) => FlagRefreshPlan::Skip,
            None => FlagRefreshPlan::Baseline {
                modseq: None,
                checked_at: now,
            },
        },
    }
}

#[derive(Debug)]
enum ImapEvent {
    Folder {
        folder: String,
        uid_validity: u32,
        total: u32,
    },
    Seen {
        ids: Vec<String>,
    },
    FlagsBatch {
        folder: String,
        uid_validity: u32,
        updates: Vec<(u32, Vec<String>)>,
        progress: Option<(u64, u64)>,
    },
    FlagsState {
        folder: String,
        uid_validity: u32,
        modseq: Option<u64>,
        flags_checked_at: i64,
    },
    GmailIdsBatch {
        updates: Vec<(String, u64)>,
    },
    /// A new UID in this folder is a Gmail duplicate of an already stored
    /// canonical message. Only cursor/folder membership is recorded.
    Duplicates {
        folder: String,
        uid_validity: u32,
        max_uid: u32,
        updates: Vec<(String, String, Option<u64>)>,
    },
    Message {
        folder: String,
        uid: u32,
        uid_validity: u32,
        flags: Vec<String>,
        internal_date: Option<DateTime<FixedOffset>>,
        raw: Vec<u8>,
        subject: Option<String>,
        message_id: Option<String>,
        search: SearchDocument,
        gmail_msgid: Option<u64>,
    },
    Done,
}

struct OpenedFolder {
    session: TlsSession,
    uid_validity: u32,
    all: Vec<u32>,
    highest_modseq: Option<u64>,
}

#[derive(Debug, Clone)]
struct FetchedBody {
    uid: u32,
    flags: Vec<String>,
    internal_date: Option<DateTime<FixedOffset>>,
    raw: Vec<u8>,
}

pub struct ImapSource {
    provider: Provider,
    config: ImapConfig,
    username: String,
    email: String,
    password: SecretString,
}

impl ImapSource {
    pub fn new(account: &Account, password: SecretString) -> Self {
        Self {
            provider: account.provider,
            config: account.imap.clone(),
            username: account.imap_username().to_string(),
            email: account.email.clone(),
            password,
        }
    }
}
#[async_trait]
impl BackupSource for ImapSource {
    fn kind(&self) -> DataKind {
        DataKind::Mail
    }

    async fn probe(&self) -> Result<()> {
        let config = self.config.clone();
        let username = self.username.clone();
        let password = self.password.clone();
        let provider = self.provider;
        tokio::task::spawn_blocking(move || {
            let mut session = connect_session(&config, &username, &password, provider)?;
            session
                .noop()
                .map_err(|error| imap_error(error, provider, "Проверка соединения IMAP"))?;
            session.logout().ok();
            Ok(())
        })
        .await
        .map_err(join_error)?
    }

    async fn sync(&self, ctx: SyncContext) -> Result<SyncReport> {
        if !self.config.is_configured() {
            return Err(CoreError::config(
                "Не задан сервер IMAP. Укажите host и порт в настройках ящика.",
            ));
        }
        let cursors = ctx.state.list_cursors(DataKind::Mail).await?;
        let repair = parse_repair_ids(&ctx.repair_ids);
        tracing::info!(
            account = %self.email,
            host = %self.config.host,
            port = self.config.port,
            security = ?self.config.security,
            repair = ctx.repair_ids.len(),
            "IMAP sync started"
        );
        let (tx, mut rx) = mpsc::channel::<ImapEvent>(32);
        let cancel = ctx.cancel.clone();
        let config = self.config.clone();
        let username = self.username.clone();
        let password = self.password.clone();
        let provider = self.provider;
        let email = self.email.clone();
        let dedupe_index = if provider == Provider::Gmail {
            ctx.sink.gmail_dedupe_index().await?
        } else {
            GmailDedupeIndex::default()
        };
        let dedupe = Arc::new(StdMutex::new(dedupe_index));
        let mut cursor_state: HashMap<String, MailCursor> = cursors
            .iter()
            .map(|(folder, value)| {
                (
                    folder.clone(),
                    serde_json::from_value::<MailCursor>(value.clone()).unwrap_or_default(),
                )
            })
            .collect();

        let worker_dedupe = dedupe.clone();
        let worker = tokio::task::spawn_blocking(move || {
            run_worker(
                &config, &username, &password, provider, &cursors, &repair, tx, cancel, dedupe,
            )
        });

        let sink = ctx.sink.clone();
        let dedupe = worker_dedupe;
        let progress = ctx.progress.clone();
        let run_id = ctx.run_id.clone();
        let mut seen: HashSet<String> = HashSet::new();
        let mut report = SyncReport::default();
        let mut completed = false;
        let mut current_folder = String::new();

        while let Some(event) = rx.recv().await {
            if ctx.cancelled() {
                break;
            }
            match event {
                ImapEvent::Folder {
                    folder,
                    uid_validity,
                    total,
                } => {
                    current_folder = folder.clone();
                    progress.emit(
                        ProgressEvent::new(&run_id, ProgressPhase::Scan)
                            .account(ctx.account.id, &email)
                            .kind(DataKind::Mail)
                            .progress(0, Some(total as u64))
                            .message(format!("Папка {folder} (UIDVALIDITY {uid_validity})")),
                    );
                }
                ImapEvent::Seen { ids } => {
                    report.seen += ids.len() as u64;
                    seen.extend(ids);
                }
                ImapEvent::FlagsBatch {
                    folder,
                    uid_validity,
                    updates,
                    progress: batch_progress,
                } => {
                    let updates: Vec<(String, Vec<String>)> = updates
                        .into_iter()
                        .map(|(uid, flags)| (format!("{folder}/{uid}#{uid_validity}"), flags))
                        .collect();
                    if !updates.is_empty() {
                        sink.update_flags_batch(&updates).await?;
                    }
                    if let Some((processed, total)) = batch_progress {
                        progress.emit(
                            ProgressEvent::new(&run_id, ProgressPhase::Scan)
                                .account(ctx.account.id, &email)
                                .kind(DataKind::Mail)
                                .progress(processed, Some(total))
                                .message(format!(
                                    "Папка {folder}: обновление флагов {processed} / {total}"
                                )),
                        );
                    }
                }
                ImapEvent::FlagsState {
                    folder,
                    uid_validity,
                    modseq,
                    flags_checked_at,
                } => {
                    let entry = cursor_state.entry(folder.clone()).or_default();
                    if entry.uidvalidity != uid_validity {
                        *entry = MailCursor {
                            uidvalidity: uid_validity,
                            ..Default::default()
                        };
                    }
                    entry.modseq = modseq;
                    entry.flags_checked_at = Some(flags_checked_at);
                    let cursor = serde_json::to_value(&*entry).map_err(|error| {
                        CoreError::internal(format!("IMAP cursor serialization: {error}"))
                    })?;
                    ctx.state
                        .set_cursor(DataKind::Mail, &folder, &cursor)
                        .await?;
                }
                ImapEvent::GmailIdsBatch { updates, .. } => {
                    if !updates.is_empty() {
                        sink.set_gmail_msgids(&updates).await?;
                    }
                }
                ImapEvent::Duplicates {
                    folder,
                    uid_validity,
                    max_uid,
                    updates,
                } => {
                    if !updates.is_empty() {
                        // The canonical item is still present on the server
                        // through this folder even if its original folder was
                        // removed or renumbered.
                        seen.extend(updates.iter().map(|(canonical, _, _)| canonical.clone()));
                        sink.add_mail_folders(&updates).await?;
                    }
                    let entry = cursor_state.entry(folder.clone()).or_default();
                    if entry.uidvalidity != uid_validity {
                        *entry = MailCursor {
                            uidvalidity: uid_validity,
                            ..Default::default()
                        };
                    }
                    entry.last_uid = entry.last_uid.max(max_uid);
                    let cursor = serde_json::to_value(&*entry).map_err(|error| {
                        CoreError::internal(format!("IMAP cursor serialization: {error}"))
                    })?;
                    ctx.state
                        .set_cursor(DataKind::Mail, &folder, &cursor)
                        .await?;
                }
                ImapEvent::Message {
                    folder,
                    uid,
                    uid_validity,
                    flags,
                    internal_date,
                    raw,
                    subject,
                    message_id,
                    search,
                    gmail_msgid,
                } => {
                    let remote_id = format!("{folder}/{uid}#{uid_validity}");
                    let relative_path = mail_path(&folder, uid, subject.as_deref());
                    let size = raw.len() as u64;
                    let entry = ArchiveEntry {
                        remote_id: remote_id.clone(),
                        scope: folder.clone(),
                        relative_path,
                        revision: None,
                        modified_at: internal_date.map(|date| date.with_timezone(&Utc)),
                        size_bytes: Some(size),
                        meta: EntryMeta {
                            folder: Some(folder.clone()),
                            uid: Some(uid),
                            uid_validity: Some(uid_validity),
                            flags: flags.clone(),
                            subject,
                            message_id,
                            gmail_msgid,
                            folders: vec![folder.clone()],
                            ..Default::default()
                        },
                        search,
                    };
                    match sink.put(entry, Box::pin(std::io::Cursor::new(raw))).await? {
                        PutOutcome::Unchanged => report.skipped += 1,
                        PutOutcome::Written | PutOutcome::Restored => report.written += 1,
                    }
                    report.bytes += size;
                    if let Some(msgid) = gmail_msgid {
                        if let Ok(mut index) = dedupe.lock() {
                            index.by_msgid.insert(msgid, remote_id.clone());
                            index.canonical_remote_ids.insert(remote_id.clone());
                        }
                    } else if provider == Provider::Gmail {
                        if let Ok(mut index) = dedupe.lock() {
                            index.missing_msgid.insert(remote_id.clone());
                            index.canonical_remote_ids.insert(remote_id.clone());
                        }
                    }
                    let entry = cursor_state.entry(folder.clone()).or_default();
                    if entry.uidvalidity != uid_validity {
                        *entry = MailCursor {
                            uidvalidity: uid_validity,
                            ..Default::default()
                        };
                    }
                    entry.last_uid = uid;
                    let cursor = serde_json::to_value(&*entry).map_err(|error| {
                        CoreError::internal(format!("IMAP cursor serialization: {error}"))
                    })?;
                    ctx.state
                        .set_cursor(DataKind::Mail, &folder, &cursor)
                        .await?;
                    let processed = report.written + report.skipped;
                    progress.emit(
                        ProgressEvent::new(&run_id, ProgressPhase::Download)
                            .account(ctx.account.id, &email)
                            .kind(DataKind::Mail)
                            .progress(processed, None)
                            .message(format!("{current_folder}: UID {uid}")),
                    );
                }
                ImapEvent::Done => {
                    completed = true;
                    break;
                }
            }
        }
        drop(rx);

        let joined = worker.await.map_err(join_error)?;
        joined?;
        if ctx.cancelled() {
            return Err(CoreError::Cancelled);
        }
        if completed {
            report.missing = sink.mark_missing(&seen).await?;
        }
        tracing::info!(
            account = %self.email,
            seen = report.seen,
            written = report.written,
            skipped = report.skipped,
            missing = report.missing,
            "IMAP sync finished"
        );
        Ok(report)
    }
}

fn join_error(error: tokio::task::JoinError) -> CoreError {
    CoreError::internal(format!("IMAP worker: {error}"))
}

fn connect_session(
    config: &ImapConfig,
    username: &str,
    password: &SecretString,
    provider: Provider,
) -> Result<TlsSession> {
    if !config.is_configured() {
        return Err(CoreError::config("Не задан сервер IMAP"));
    }
    if config.security == TlsMode::Plain {
        return Err(CoreError::config(
            "IMAP без шифрования не поддерживается. Используйте SSL/TLS (порт 993) или STARTTLS.",
        ));
    }
    let tls = TlsConnector::builder()
        .build()
        .map_err(|error| CoreError::protocol("IMAP", format!("TLS: {error}")))?;
    let address = (config.host.as_str(), config.port);
    let client = match config.security {
        TlsMode::Implicit => imap::connect(address, &config.host, &tls),
        TlsMode::StartTls => imap::connect_starttls(address, &config.host, &tls),
        TlsMode::Plain => unreachable!(),
    }
    .map_err(|error| imap_error(error, provider, "Подключение к IMAP"))?;
    match config.auth {
        ImapAuth::Password => client
            .login(username, password.expose())
            .map_err(|(error, _)| {
                tracing::error!(
                    provider = ?provider,
                    error = %error,
                    detail = %imap_error_detail(&error),
                    "IMAP login failed"
                );
                CoreError::protocol(
                    "IMAP",
                    format!(
                        "Сервер отклонил логин или пароль: {error}. {}",
                        CoreError::login_hint(provider)
                    ),
                )
            }),
        ImapAuth::OAuth2 => {
            let authenticator = XOAuth2Authenticator {
                payload: format!(
                    "user={username}\x01auth=Bearer {}\x01\x01",
                    password.expose()
                ),
                responded: Cell::new(false),
            };
            client
                .authenticate("XOAUTH2", &authenticator)
                .map_err(|(error, _)| {
                    tracing::error!(
                        provider = ?provider,
                        error = %error,
                        detail = %imap_error_detail(&error),
                        "IMAP XOAUTH2 authentication failed"
                    );
                    CoreError::protocol(
                        "IMAP",
                        format!(
                            "Сервер отклонил OAuth-токен: {error}. Выполните повторный вход через Google в настройках ящика."
                        ),
                    )
                })
        }
    }
}

/// SASL XOAUTH2 authenticator for the `imap` crate. The server sends an empty
/// challenge first; after an error challenge we must answer with an empty
/// response so the server can terminate the authentication exchange.
struct XOAuth2Authenticator {
    payload: String,
    responded: Cell<bool>,
}

impl imap::Authenticator for XOAuth2Authenticator {
    type Response = Vec<u8>;

    fn process(&self, _challenge: &[u8]) -> Self::Response {
        if self.responded.replace(true) {
            Vec::new()
        } else {
            self.payload.as_bytes().to_vec()
        }
    }
}

fn imap_error(error: imap::Error, provider: Provider, action: &str) -> CoreError {
    let detail = imap_error_detail(&error);
    tracing::error!(
        action,
        provider = ?provider,
        error = %error,
        detail = %detail,
        "IMAP operation failed"
    );
    let hint = match &error {
        imap::Error::Parse(_) => {
            "Сервер вернул нестандартный или неполный IMAP-ответ. Приложение пытается \
             загрузить проблемные письма по одному; подробности записаны в лог."
        }
        imap::Error::Io(_) | imap::Error::ConnectionLost => {
            "Соединение с IMAP-сервером было прервано. Приложение повторяет подключение; \
             после ошибки запуск продолжится с сохранённого курсора."
        }
        imap::Error::No(_) | imap::Error::Bad(_) => CoreError::login_hint(provider),
        _ => {
            "Проверьте сетевое соединение и повторите запуск; уже загруженные письма \
              сохранятся в архиве."
        }
    };
    CoreError::protocol("IMAP", format!("{action}: {error}. {hint}"))
}

/// Best-effort, redacted diagnostic for the imap parser. We intentionally cut
/// the debug representation before message data to avoid writing e-mail bodies
/// to logs.
fn imap_error_detail(error: &imap::Error) -> String {
    use imap::error::ParseError;
    let raw = match error {
        imap::Error::Parse(ParseError::Unexpected(detail)) => detail.clone(),
        imap::Error::Parse(ParseError::Invalid(bytes)) => {
            String::from_utf8_lossy(bytes).to_string()
        }
        imap::Error::Parse(ParseError::DataNotUtf8(bytes, _)) => {
            String::from_utf8_lossy(bytes).to_string()
        }
        imap::Error::Parse(ParseError::Authentication(detail, error)) => {
            format!("{detail} {:?}", error)
        }
        other => other.to_string(),
    };
    let mut detail = raw.replace(['\r', '\n', '\t'], " ");
    if let Some(position) = detail.find("Data(") {
        detail.truncate(position);
        detail.push_str("<literal omitted>");
    }
    detail.chars().take(600).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_fetch_skips_progress_status_lines() {
        let raw = b"* OK [INPROGRESS (\"a16\" 296 969)] Processed 30% of the mailbox, ETA 1:56\r\n\
                    * 1 FETCH (UID 291 FLAGS (\\Seen) INTERNALDATE \"01-Jan-2026 10:00:00 +0000\" BODY[] {5}\r\nhello)\r\n\
                    * 2 FETCH (UID 292 BODY[] {3}\r\nabc)\r\n";
        let fetches = parse_raw_fetches(raw);
        assert_eq!(fetches.len(), 2);
        assert_eq!(fetches[0].uid, Some(291));
        assert_eq!(fetches[0].body.as_deref(), Some(b"hello".as_slice()));
        assert_eq!(fetches[1].uid, Some(292));
        assert_eq!(fetches[1].body.as_deref(), Some(b"abc".as_slice()));
    }

    #[test]
    fn xoauth2_authenticator_sends_payload_once() {
        let authenticator = XOAuth2Authenticator {
            payload: "user=user@example.com\x01auth=Bearer token\x01\x01".into(),
            responded: Cell::new(false),
        };
        // First server challenge: send the XOAUTH2 payload.
        assert_eq!(
            imap::Authenticator::process(&authenticator, b""),
            b"user=user@example.com\x01auth=Bearer token\x01\x01".to_vec()
        );
        // Error challenge: answer empty so the server can end the exchange.
        assert!(imap::Authenticator::process(&authenticator, b"error").is_empty());
    }

    #[test]
    fn parse_error_detail_does_not_leak_literal_data() {
        let error = imap::Error::Parse(imap::error::ParseError::Unexpected(
            "Fetch { data: Data(Some(b\"private message body\")) }".into(),
        ));
        let detail = imap_error_detail(&error);
        assert!(!detail.contains("private message body"));
        assert!(detail.contains("<literal omitted>"));
    }

    #[test]
    fn legacy_cursor_parses_and_roundtrips_new_fields() {
        let legacy = serde_json::json!({"uidvalidity": 3, "last_uid": 132731});
        let cursor: MailCursor = serde_json::from_value(legacy).unwrap();
        assert_eq!(cursor.last_uid, 132731);
        assert_eq!(cursor.uidvalidity, 3);
        assert_eq!(cursor.modseq, None);
        assert_eq!(cursor.flags_checked_at, None);

        let enhanced = MailCursor {
            last_uid: 133000,
            uidvalidity: 3,
            modseq: Some(9001),
            flags_checked_at: Some(1_700_000_000),
        };
        let value = serde_json::to_value(&enhanced).unwrap();
        assert_eq!(value["last_uid"], 133000);
        assert_eq!(value["modseq"], 9001);
        assert_eq!(value["flags_checked_at"], 1_700_000_000u64);
        let roundtrip: MailCursor = serde_json::from_value(value).unwrap();
        assert_eq!(roundtrip, enhanced);
    }

    #[test]
    fn select_response_codes_and_fetch_modseq_are_parsed() {
        let select = b"* FLAGS (\\Answered \\Flagged)\r\n\
                       * OK [UIDVALIDITY 3] UIDs valid\r\n\
                       * OK [HIGHESTMODSEQ 987654] Highest\r\n\
                       * 23721 EXISTS\r\n";
        assert_eq!(response_code_u64(select, "UIDVALIDITY"), Some(3));
        assert_eq!(response_code_u64(select, "HIGHESTMODSEQ"), Some(987654));

        let fetch = b"* 1 FETCH (UID 101 FLAGS (\\Seen) MODSEQ (123456789))\r\n\
                      * 2 FETCH (UID 102 FLAGS (\\Seen \\Flagged) MODSEQ (123456790))\r\n";
        let fetches = parse_raw_fetches(fetch);
        assert_eq!(fetches.len(), 2);
        assert_eq!(fetches[0].uid, Some(101));
        assert_eq!(fetches[0].modseq, Some(123456789));
        assert_eq!(fetches[1].uid, Some(102));
        assert_eq!(fetches[1].modseq, Some(123456790));
    }

    #[test]
    fn condstore_is_used_incrementally_and_fallback_full_refresh_is_throttled() {
        let legacy = MailCursor {
            uidvalidity: 3,
            last_uid: 50,
            modseq: None,
            flags_checked_at: None,
        };
        assert_eq!(
            plan_flag_refresh(&legacy, Some(500), 1_000),
            FlagRefreshPlan::Baseline {
                modseq: Some(500),
                checked_at: 1_000
            }
        );

        let baseline = MailCursor {
            modseq: Some(500),
            flags_checked_at: Some(1_000),
            ..legacy.clone()
        };
        assert_eq!(
            plan_flag_refresh(&baseline, Some(640), 2_000),
            FlagRefreshPlan::Condstore { since: 500 }
        );
        assert_eq!(
            plan_flag_refresh(&baseline, None, 2_000),
            FlagRefreshPlan::Skip
        );
        assert_eq!(
            plan_flag_refresh(&baseline, None, 1_000 + FULL_FLAG_REFRESH_INTERVAL_SECS),
            FlagRefreshPlan::Full
        );

        let stale_modseq = MailCursor {
            modseq: Some(900),
            flags_checked_at: Some(1_000),
            ..legacy.clone()
        };
        assert_eq!(
            plan_flag_refresh(&stale_modseq, Some(640), 2_000),
            FlagRefreshPlan::Baseline {
                modseq: Some(640),
                checked_at: 2_000
            }
        );
        assert_eq!(
            plan_flag_refresh(&legacy, None, 2_000),
            FlagRefreshPlan::Baseline {
                modseq: None,
                checked_at: 2_000
            }
        );
    }

    #[test]
    fn mailbox_names_are_quoted_for_raw_select() {
        assert_eq!(
            quote_mailbox("[Gmail]/&BBIEQQRP- &BD8EPgRHBEIEMA-"),
            "\"[Gmail]/&BBIEQQRP- &BD8EPgRHBEIEMA-\""
        );
        assert_eq!(quote_mailbox("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }

    #[test]
    fn gmail_msgid_fetch_response_is_parsed() {
        let raw = b"* 1 FETCH (UID 101 X-GM-MSGID 1834567890123456789)\r\n\
                    * 2 FETCH (X-GM-MSGID 1834567890123456790 UID 102)\r\n\
                    * 3 FETCH (UID 103 FLAGS (\\Seen))\r\n\
                    * OK [HIGHESTMODSEQ 12] done\r\n";
        assert!(
            imap_proto::parse_response(b"* 1 FETCH (UID 101 X-GM-MSGID 1834567890123456789)\r\n")
                .is_ok(),
            "the IMAP response reader must accept Gmail's X-GM-MSGID attribute"
        );
        let parsed = parse_gmail_msgid_response(raw);
        assert_eq!(parsed.get(&101), Some(&1834567890123456789));
        assert_eq!(parsed.get(&102), Some(&1834567890123456790));
        assert!(!parsed.contains_key(&103));
        assert_eq!(parsed.len(), 2);
    }
}

const MAX_INDEX_BODY: usize = 1_000_000;

fn search_document(message: &mail_parser::Message<'_>) -> SearchDocument {
    let subject = message.subject().map(str::to_string);
    let from = message.from().map(format_address_list);
    let to = message.to().map(format_address_list);
    let sent_at = message
        .date()
        .and_then(|date| chrono::DateTime::from_timestamp(date.to_timestamp(), 0));
    let mut body = message
        .text_bodies()
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();
    if body.is_empty() {
        if let Some(preview) = message.body_preview(MAX_INDEX_BODY) {
            body = preview.trim().to_string();
        }
    }
    if body.len() > MAX_INDEX_BODY {
        body.truncate(MAX_INDEX_BODY);
        while !body.is_char_boundary(body.len()) {
            body.pop();
        }
    }
    SearchDocument {
        subject,
        from,
        to,
        sent_at,
        body: (!body.is_empty()).then_some(body),
        has_attachments: message.attachments().next().is_some(),
    }
}

fn format_address_list(list: mail_parser::AddressList<'_>) -> String {
    list.mailboxes()
        .map(|mailbox| match (mailbox.name(), mailbox.address()) {
            (Some(name), Some(address)) => format!("{name} <{address}>"),
            (None, Some(address)) => address.to_string(),
            (Some(name), None) => name.to_string(),
            (None, None) => String::new(),
        })
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_flag(value: &str) -> imap::types::Flag<'static> {
    use imap::types::Flag;
    match value.to_ascii_lowercase().as_str() {
        "\\seen" => Flag::Seen,
        "\\answered" => Flag::Answered,
        "\\flagged" => Flag::Flagged,
        "\\deleted" => Flag::Deleted,
        "\\draft" => Flag::Draft,
        "\\recent" => Flag::Recent,
        _ => Flag::Custom(Cow::Owned(value.to_string())),
    }
}

fn parse_repair_ids(ids: &[String]) -> HashSet<(String, u32)> {
    let mut result = HashSet::new();
    for id in ids {
        let without_generation = id.split('#').next().unwrap_or(id);
        let Some((folder, uid)) = without_generation.rsplit_once('/') else {
            continue;
        };
        if let Ok(uid) = uid.parse::<u32>() {
            result.insert((folder.to_string(), uid));
        }
    }
    result
}

fn cursor_for(
    cursors: &HashMap<String, serde_json::Value>,
    folder: &str,
    uid_validity: u32,
) -> MailCursor {
    let Some(value) = cursors.get(folder) else {
        return MailCursor::default();
    };
    let cursor: MailCursor = serde_json::from_value(value.clone()).unwrap_or_default();
    if cursor.uidvalidity == uid_validity {
        cursor
    } else {
        MailCursor::default()
    }
}

fn response_code_u64(bytes: &[u8], code: &str) -> Option<u64> {
    let text = String::from_utf8_lossy(bytes).to_ascii_uppercase();
    let needle = format!("[{code} ");
    let index = text.find(&needle)? + needle.len();
    let digits: String = text[index..]
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn quote_mailbox(name: &str) -> String {
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for character in name.chars() {
        match character {
            '\\' | '"' => {
                quoted.push('\\');
                quoted.push(character);
            }
            '\r' | '\n' => {}
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

fn is_imap_auth_error(error: &CoreError) -> bool {
    matches!(
        error,
        CoreError::Protocol { protocol, message }
            if *protocol == "IMAP"
                && (message.contains("Сервер отклонил логин")
                    || message.contains("Сервер отклонил OAuth-токен"))
    )
}

fn open_folder_with_retry(
    config: &ImapConfig,
    username: &str,
    password: &SecretString,
    provider: Provider,
    folder: &str,
    cancel: &CancellationToken,
) -> Result<OpenedFolder> {
    let mut last_error = CoreError::protocol("IMAP", format!("Не удалось открыть папку {folder}"));
    for attempt in 1..=3 {
        if cancel.is_cancelled() {
            return Err(CoreError::Cancelled);
        }
        if attempt > 1 {
            std::thread::sleep(std::time::Duration::from_secs(2 * (attempt as u64 - 1)));
        }
        let mut session = match connect_session(config, username, password, provider) {
            Ok(session) => session,
            Err(error) => {
                if is_imap_auth_error(&error) {
                    return Err(error);
                }
                tracing::warn!(folder = %folder, attempt, error = %error, "IMAP connect failed while opening folder; retrying");
                last_error = error;
                continue;
            }
        };
        let supports_condstore = match session.capabilities() {
            Ok(capabilities) => capabilities.has_str("CONDSTORE"),
            Err(_) => false,
        };
        let mut uid_validity = 0_u32;
        let mut highest_modseq = None;
        let mut selected_with_condstore = false;
        if supports_condstore {
            let command = format!("SELECT {} (CONDSTORE)", quote_mailbox(folder));
            match session.run_command_and_read_response(command) {
                Ok(bytes) => {
                    if let Some(validity) = response_code_u64(&bytes, "UIDVALIDITY") {
                        uid_validity = validity as u32;
                        highest_modseq = response_code_u64(&bytes, "HIGHESTMODSEQ");
                        selected_with_condstore = true;
                        if highest_modseq.is_none() {
                            tracing::debug!(
                                folder = %folder,
                                "IMAP mailbox has no HIGHESTMODSEQ; using periodic flag refresh"
                            );
                        }
                    } else {
                        tracing::warn!(
                            folder = %folder,
                            attempt,
                            "IMAP SELECT (CONDSTORE) response had no UIDVALIDITY; retrying a plain SELECT"
                        );
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        folder = %folder,
                        attempt,
                        error = %error,
                        "IMAP SELECT (CONDSTORE) failed; retrying a plain SELECT"
                    );
                }
            }
        }
        if !selected_with_condstore {
            let mailbox = match session.select(folder) {
                Ok(mailbox) => mailbox,
                Err(error) => {
                    let mapped = imap_error(error, provider, &format!("SELECT {folder}"));
                    tracing::warn!(folder = %folder, attempt, error = %mapped, "IMAP SELECT failed; reconnecting and retrying");
                    last_error = mapped;
                    let _ = session.logout();
                    continue;
                }
            };
            uid_validity = mailbox.uid_validity.unwrap_or(0);
            highest_modseq = None;
        }
        let mut all: Vec<u32> = match session.uid_search("ALL") {
            Ok(uids) => uids.into_iter().collect(),
            Err(error) => {
                let mapped = imap_error(error, provider, &format!("UID SEARCH {folder}"));
                tracing::warn!(folder = %folder, attempt, error = %mapped, "IMAP UID SEARCH failed; reconnecting and retrying");
                last_error = mapped;
                let _ = session.logout();
                continue;
            }
        };
        all.sort_unstable();
        return Ok(OpenedFolder {
            session,
            uid_validity,
            all,
            highest_modseq,
        });
    }
    Err(last_error)
}

fn run_worker(
    config: &ImapConfig,
    username: &str,
    password: &SecretString,
    provider: Provider,
    cursors: &HashMap<String, serde_json::Value>,
    repair: &HashSet<(String, u32)>,
    tx: mpsc::Sender<ImapEvent>,
    cancel: CancellationToken,
    dedupe: Arc<StdMutex<GmailDedupeIndex>>,
) -> Result<()> {
    let mut folders: Option<Vec<String>> = None;
    let mut last_error = CoreError::protocol("IMAP", "Не удалось получить список папок");
    for attempt in 1..=3 {
        if cancel.is_cancelled() {
            return Ok(());
        }
        if attempt > 1 {
            std::thread::sleep(std::time::Duration::from_secs(2 * (attempt as u64 - 1)));
        }
        let mut session = match connect_session(config, username, password, provider) {
            Ok(session) => session,
            Err(error) => {
                if is_imap_auth_error(&error) {
                    return Err(error);
                }
                tracing::warn!(attempt, error = %error, "IMAP connect failed while listing folders; retrying");
                last_error = error;
                continue;
            }
        };
        match session.list(None, Some("*")) {
            Ok(names) => {
                let mut list: Vec<String> = names
                    .iter()
                    .filter(|name| {
                        !name.attributes().iter().any(|attribute| {
                            matches!(attribute, imap::types::NameAttribute::NoSelect)
                        })
                    })
                    .map(|name| name.name().to_string())
                    .filter(|name| !name.is_empty())
                    .collect();
                list.sort();
                list.dedup();
                if provider == Provider::Gmail {
                    // Process canonical folders first: INBOX, labels, other
                    // Gmail folders, virtual duplicate views last.
                    list.sort_by(|left, right| {
                        gmail_folder_priority(left)
                            .cmp(&gmail_folder_priority(right))
                            .then_with(|| left.cmp(right))
                    });
                }
                let _ = session.logout();
                folders = Some(list);
                break;
            }
            Err(error) => {
                last_error = imap_error(error, provider, "Список папок");
                if is_imap_auth_error(&last_error) {
                    return Err(last_error);
                }
                tracing::warn!(attempt, error = %last_error, "IMAP folder list failed; retrying");
                let _ = session.logout();
            }
        }
    }
    let Some(folders) = folders else {
        return Err(last_error);
    };

    let send = |event: ImapEvent| -> bool { tx.blocking_send(event).is_ok() };
    let mut folder_errors: Vec<String> = Vec::new();

    for folder in folders {
        if cancel.is_cancelled() {
            return Ok(());
        }
        // Use a fresh authenticated session per folder. Gmail (and other
        // providers) can drop connections after a long large-mailbox transfer;
        // a fresh session for the next folder avoids losing the whole sync.
        let OpenedFolder {
            mut session,
            uid_validity,
            all,
            highest_modseq,
        } = match open_folder_with_retry(config, username, password, provider, &folder, &cancel) {
            Ok(opened) => opened,
            Err(error) if error.is_cancelled() => return Ok(()),
            Err(error) => {
                if is_imap_auth_error(&error) {
                    return Err(error);
                }
                tracing::error!(folder = %folder, error = %error, "IMAP folder failed after retries; continuing with next folder");
                folder_errors.push(format!("{folder}: {error}"));
                continue;
            }
        };

        if !send(ImapEvent::Folder {
            folder: folder.clone(),
            uid_validity,
            total: all.len() as u32,
        }) {
            return Ok(());
        }

        // Complete list of UIDs lets the sink mark messages deleted remotely.
        for chunk in all.chunks(1000) {
            let ids = chunk
                .iter()
                .map(|uid| format!("{folder}/{uid}#{uid_validity}"))
                .collect();
            if !send(ImapEvent::Seen { ids }) {
                return Ok(());
            }
        }

        let stored_cursor = cursor_for(cursors, &folder, uid_validity);
        let last_uid = stored_cursor.last_uid;
        let repair_uids: HashSet<u32> = repair
            .iter()
            .filter(|(repair_folder, _)| repair_folder == &folder)
            .map(|(_, uid)| *uid)
            .collect();
        let new_uids: Vec<u32> = all
            .iter()
            .copied()
            .filter(|uid| *uid > last_uid || repair_uids.contains(uid))
            .collect();
        tracing::info!(
            folder = %folder,
            uid_validity,
            total = all.len(),
            last_uid,
            new = new_uids.len(),
            repair = repair_uids.len(),
            "IMAP folder prepared"
        );

        // Flag refresh for messages that are already in the archive. This is
        // incremental (or throttled) so a repeat run with no new mail does not
        // repeatedly fetch flags for tens of thousands of messages.
        let old_uids: Vec<u32> = all
            .iter()
            .copied()
            .filter(|uid| *uid <= last_uid && !repair_uids.contains(uid))
            .collect();
        if !old_uids.is_empty() {
            let now = Utc::now().timestamp();
            match plan_flag_refresh(&stored_cursor, highest_modseq, now) {
                FlagRefreshPlan::Condstore { since } => {
                    tracing::info!(
                        folder = %folder,
                        since_modseq = since,
                        highest_modseq = ?highest_modseq,
                        old = old_uids.len(),
                        "IMAP CONDSTORE incremental flag refresh"
                    );
                    let query = format!("(UID FLAGS) (CHANGEDSINCE {since})");
                    match raw_uid_fetch(&mut session, "1:*", &query) {
                        Ok(fetches) => {
                            let old_set: HashSet<u32> = old_uids.iter().copied().collect();
                            let mut updates = Vec::new();
                            let mut observed_modseq = since;
                            for fetch in fetches {
                                if let Some(modseq) = fetch.modseq {
                                    observed_modseq = observed_modseq.max(modseq);
                                }
                                let Some(uid) = fetch.uid else { continue };
                                if old_set.contains(&uid) {
                                    updates.push((uid, fetch.flags));
                                }
                            }
                            if let Some(highest) = highest_modseq {
                                observed_modseq = observed_modseq.max(highest);
                            }
                            if !updates.is_empty()
                                && !send(ImapEvent::FlagsBatch {
                                    folder: folder.clone(),
                                    uid_validity,
                                    updates,
                                    progress: None,
                                })
                            {
                                return Ok(());
                            }
                            if !send(ImapEvent::FlagsState {
                                folder: folder.clone(),
                                uid_validity,
                                modseq: Some(observed_modseq),
                                flags_checked_at: now,
                            }) {
                                return Ok(());
                            }
                        }
                        Err(error) => {
                            tracing::warn!(
                                folder = %folder,
                                error = %error,
                                detail = %imap_error_detail(&error),
                                "IMAP CONDSTORE flag refresh failed; keeping the previous modseq baseline"
                            );
                        }
                    }
                }
                FlagRefreshPlan::Full => {
                    tracing::info!(
                        folder = %folder,
                        old = old_uids.len(),
                        "IMAP full flag refresh (CONDSTORE is not available)"
                    );
                    let total = old_uids.len() as u64;
                    let mut processed = 0_u64;
                    let mut refresh_ok = true;
                    for chunk in old_uids.chunks(500) {
                        if cancel.is_cancelled() {
                            return Ok(());
                        }
                        let set = join_uids(chunk);
                        let fetches = match raw_uid_fetch(&mut session, &set, "(UID FLAGS)") {
                            Ok(fetches) => fetches,
                            Err(error) => {
                                tracing::warn!(
                                    folder = %folder,
                                    error = %error,
                                    detail = %imap_error_detail(&error),
                                    "IMAP: не удалось обновить флаги писем; повторю при следующем запуске"
                                );
                                refresh_ok = false;
                                break;
                            }
                        };
                        let updates: Vec<(u32, Vec<String>)> = fetches
                            .into_iter()
                            .filter_map(|fetch| fetch.uid.map(|uid| (uid, fetch.flags)))
                            .collect();
                        processed = processed.saturating_add(chunk.len() as u64).min(total);
                        if !send(ImapEvent::FlagsBatch {
                            folder: folder.clone(),
                            uid_validity,
                            updates,
                            progress: Some((processed, total)),
                        }) {
                            return Ok(());
                        }
                    }
                    if refresh_ok
                        && !send(ImapEvent::FlagsState {
                            folder: folder.clone(),
                            uid_validity,
                            modseq: highest_modseq,
                            flags_checked_at: now,
                        })
                    {
                        return Ok(());
                    }
                }
                FlagRefreshPlan::Baseline { modseq, checked_at } => {
                    tracing::info!(
                        folder = %folder,
                        modseq = ?modseq,
                        old = old_uids.len(),
                        "IMAP flag-refresh baseline recorded; old flags are not re-fetched on this run"
                    );
                    if !send(ImapEvent::FlagsState {
                        folder: folder.clone(),
                        uid_validity,
                        modseq,
                        flags_checked_at: checked_at,
                    }) {
                        return Ok(());
                    }
                }
                FlagRefreshPlan::Skip => {
                    tracing::debug!(
                        folder = %folder,
                        last_checked_at = ?stored_cursor.flags_checked_at,
                        "IMAP old flag refresh skipped: refresh interval has not elapsed"
                    );
                }
            }
        }

        if provider == Provider::Gmail {
            // Backfill Gmail message ids for canonical items that do not have
            // one persisted yet (including mail archived by old versions).
            let missing_uids: Vec<u32> = {
                let index = dedupe
                    .lock()
                    .map_err(|_| CoreError::internal("Gmail dedupe index lock poisoned"))?;
                all.iter()
                    .copied()
                    .filter(|uid| {
                        index
                            .missing_msgid
                            .contains(&format!("{folder}/{uid}#{uid_validity}"))
                    })
                    .collect()
            };
            if !missing_uids.is_empty() {
                let mut backfill_ok = true;
                for chunk in missing_uids.chunks(400) {
                    if cancel.is_cancelled() {
                        return Ok(());
                    }
                    let set = join_uids(chunk);
                    match raw_gmail_msgids(&mut session, &set) {
                        Ok(found) => {
                            let mut updates = Vec::new();
                            for uid in chunk {
                                let Some(msgid) = found.get(uid).copied() else {
                                    continue;
                                };
                                let remote_id = format!("{folder}/{uid}#{uid_validity}");
                                if let Ok(mut index) = dedupe.lock() {
                                    index.missing_msgid.remove(&remote_id);
                                    index.by_msgid.insert(msgid, remote_id.clone());
                                }
                                updates.push((remote_id, msgid));
                            }
                            if !updates.is_empty() && !send(ImapEvent::GmailIdsBatch { updates }) {
                                return Ok(());
                            }
                        }
                        Err(error) => {
                            tracing::warn!(
                                folder = %folder,
                                error = %error,
                                detail = %imap_error_detail(&error),
                                "IMAP Gmail X-GM-MSGID backfill failed; will retry next run"
                            );
                            backfill_ok = false;
                            break;
                        }
                    }
                }
                if backfill_ok {
                    tracing::info!(
                        folder = %folder,
                        missing = missing_uids.len(),
                        "Gmail X-GM-MSGID backfill completed"
                    );
                }
            }

            for meta_chunk in new_uids.chunks(200) {
                if cancel.is_cancelled() {
                    return Ok(());
                }
                let set = join_uids(meta_chunk);
                let fetched = match raw_gmail_msgids(&mut session, &set) {
                    Ok(found) => found,
                    Err(error) => {
                        tracing::warn!(
                            folder = %folder,
                            error = %error,
                            detail = %imap_error_detail(&error),
                            uids = ?meta_chunk,
                            "IMAP Gmail X-GM-MSGID lookup failed; messages will be checked on the next run"
                        );
                        HashMap::new()
                    }
                };
                let mut unique = Vec::new();
                let mut duplicates: Vec<(u32, String, String, Option<u64>)> = Vec::new();
                let mut chunk_known: HashMap<u64, String> = HashMap::new();
                for &uid in meta_chunk {
                    let msgid = fetched.get(&uid).copied();
                    let canonical = if let Some(msgid) = msgid {
                        let from_archive = dedupe
                            .lock()
                            .ok()
                            .and_then(|index| index.by_msgid.get(&msgid).cloned());
                        from_archive.or_else(|| chunk_known.get(&msgid).cloned())
                    } else {
                        None
                    };
                    if let Some(canonical) = canonical {
                        duplicates.push((uid, canonical, folder.clone(), msgid));
                    } else {
                        if let Some(msgid) = msgid {
                            chunk_known.insert(msgid, format!("{folder}/{uid}#{uid_validity}"));
                        }
                        unique.push(uid);
                    }
                }
                if !unique.is_empty() {
                    let ids: HashMap<u32, u64> = unique
                        .iter()
                        .filter_map(|uid| fetched.get(uid).map(|msgid| (*uid, *msgid)))
                        .collect();
                    if !fetch_and_emit_bodies(
                        &mut session,
                        provider,
                        &folder,
                        uid_validity,
                        &unique,
                        &ids,
                        &cancel,
                        &dedupe,
                        &send,
                    ) {
                        return Ok(());
                    }
                }
                if !duplicates.is_empty() {
                    let max_uid = duplicates
                        .iter()
                        .map(|(uid, _, _, _)| *uid)
                        .max()
                        .unwrap_or_default();
                    let count = duplicates.len();
                    let updates = duplicates
                        .into_iter()
                        .map(|(_, canonical, folder, msgid)| (canonical, folder, msgid))
                        .collect();
                    tracing::debug!(
                        folder = %folder,
                        count,
                        max_uid,
                        "Gmail duplicate new messages skipped (bodies not downloaded)"
                    );
                    if !send(ImapEvent::Duplicates {
                        folder: folder.clone(),
                        uid_validity,
                        max_uid,
                        updates,
                    }) {
                        return Ok(());
                    }
                }
            }
        } else if !fetch_and_emit_bodies(
            &mut session,
            provider,
            &folder,
            uid_validity,
            &new_uids,
            &HashMap::new(),
            &cancel,
            &dedupe,
            &send,
        ) {
            return Ok(());
        }
        let _ = session.logout();
    }

    if !folder_errors.is_empty() {
        return Err(CoreError::protocol(
            "IMAP",
            format!(
                "Не удалось синхронизировать папки: {}",
                folder_errors.join("; ")
            ),
        ));
    }
    send(ImapEvent::Done);
    Ok(())
}

/// Downloads full bodies only for messages that are not known Gmail
/// duplicates. `gmail_ids` holds the already fetched `X-GM-MSGID` for these
/// UIDs so the meta stored with each message carries the account-wide id.
#[allow(clippy::too_many_arguments)]
fn fetch_and_emit_bodies<F: Fn(ImapEvent) -> bool>(
    session: &mut TlsSession,
    provider: Provider,
    folder: &str,
    uid_validity: u32,
    uids: &[u32],
    gmail_ids: &HashMap<u32, u64>,
    cancel: &CancellationToken,
    dedupe: &Arc<StdMutex<GmailDedupeIndex>>,
    send: &F,
) -> bool {
    for chunk in uids.chunks(10) {
        if cancel.is_cancelled() {
            return false;
        }
        tracing::debug!(
            folder = %folder,
            uids = ?chunk,
            "IMAP BODY batch fetch"
        );
        let messages = fetch_batch(session, provider, folder, chunk);
        let fetched = messages.len();
        for message in messages {
            let FetchedBody {
                uid,
                flags,
                mut internal_date,
                raw,
            } = message;
            if internal_date.is_none() {
                internal_date = fetch_internal_date(session, uid);
            }
            let parser = MessageParser::default();
            let parsed = parser.parse(&raw);
            let subject = parsed
                .as_ref()
                .and_then(|message| message.subject())
                .map(str::to_string);
            let message_id = parsed
                .as_ref()
                .and_then(|message| message.message_id())
                .map(str::to_string);
            let mut search = parsed.as_ref().map(search_document).unwrap_or_default();
            if search.sent_at.is_none() {
                // Drafts often have no Date header; INTERNALDATE is the
                // server-side timestamp mail clients display.
                search.sent_at = internal_date.map(|date| date.with_timezone(&Utc));
            }
            tracing::debug!(
                folder = %folder,
                uid,
                bytes = raw.len(),
                "IMAP message body fetched"
            );
            let gmail_msgid = gmail_ids.get(&uid).copied();
            let remote_id = format!("{folder}/{uid}#{uid_validity}");
            if let Some(msgid) = gmail_msgid {
                if let Ok(mut index) = dedupe.lock() {
                    index.missing_msgid.remove(&remote_id);
                    index.by_msgid.insert(msgid, remote_id.clone());
                    index.canonical_remote_ids.insert(remote_id);
                }
            } else if provider == Provider::Gmail {
                if let Ok(mut index) = dedupe.lock() {
                    index.missing_msgid.insert(remote_id.clone());
                    index.canonical_remote_ids.insert(remote_id);
                }
            }
            if !send(ImapEvent::Message {
                folder: folder.to_string(),
                uid,
                uid_validity,
                flags,
                internal_date,
                raw,
                subject,
                message_id,
                search,
                gmail_msgid,
            }) {
                return false;
            }
        }
        if fetched < chunk.len() {
            tracing::warn!(
                folder = %folder,
                requested = chunk.len(),
                fetched,
                "IMAP: часть писем не удалось прочитать и она пропущена; подробности выше"
            );
        }
    }
    true
}

/// Fetches Gmail's immutable message ids for the given UIDs using a tiny
/// FETCH command. The response contains a Gmail extension attribute that the
/// generic `imap-proto` parser does not know, so extract the two integers
/// directly from each untagged FETCH line.
fn raw_gmail_msgids(
    session: &mut TlsSession,
    uid_set: &str,
) -> std::result::Result<HashMap<u32, u64>, imap::Error> {
    let command = format!("UID FETCH {uid_set} (UID X-GM-MSGID)");
    let bytes = session.run_command_and_read_response(command)?;
    Ok(parse_gmail_msgid_response(&bytes))
}

fn parse_gmail_msgid_response(bytes: &[u8]) -> HashMap<u32, u64> {
    let text = String::from_utf8_lossy(bytes);
    let mut result = HashMap::new();
    for line in text.split(['\r', '\n']).filter(|line| !line.is_empty()) {
        let upper = line.to_ascii_uppercase();
        if !upper.contains("FETCH") {
            continue;
        }
        let Some(uid) = number_after(&upper, "UID ") else {
            continue;
        };
        let Some(msgid) = number_after::<u64>(&upper, "X-GM-MSGID ") else {
            continue;
        };
        result.insert(uid, msgid);
    }
    result
}

fn number_after<T: std::str::FromStr>(upper: &str, key: &str) -> Option<T> {
    let mut start = 0_usize;
    while let Some(offset) = upper[start..].find(key) {
        let pos = start + offset + key.len();
        let digits: String = upper[pos..]
            .trim_start()
            .chars()
            .take_while(|character| character.is_ascii_digit())
            .collect();
        if let Ok(value) = digits.parse::<T>() {
            return Some(value);
        }
        start = pos;
    }
    None
}

fn join_uids(uids: &[u32]) -> String {
    uids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

const BODY_QUERY: &str = "(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[])";
const BODY_QUERY_NO_DATE: &str = "(UID FLAGS BODY.PEEK[])";
const BODY_QUERY_MINIMAL: &str = "(UID BODY.PEEK[])";
const BODY_QUERY_RFC822: &str = "(UID RFC822)";

#[derive(Default)]
struct RawFetch {
    uid: Option<u32>,
    flags: Vec<String>,
    internal_date: Option<DateTime<FixedOffset>>,
    body: Option<Vec<u8>>,
    modseq: Option<u64>,
}

/// `imap::Session::uid_fetch` rejects any untagged response that is not a
/// FETCH. Some servers send RFC-allowed progress updates such as
/// `* OK [INPROGRESS ...]` while indexing a large mailbox. That made one
/// harmless progress line abort a batch and every single-message retry.
/// Use the raw command reader and skip all non-FETCH responses instead.
fn raw_uid_fetch(
    session: &mut TlsSession,
    uid_set: &str,
    query: &str,
) -> std::result::Result<Vec<RawFetch>, imap::Error> {
    let command = format!("UID FETCH {uid_set} {query}");
    let bytes = session.run_command_and_read_response(command)?;
    Ok(parse_raw_fetches(&bytes))
}

fn parse_raw_fetches(bytes: &[u8]) -> Vec<RawFetch> {
    use imap_proto::{AttributeValue, Response};
    let mut input: &[u8] = bytes;
    let mut result = Vec::new();
    while !input.is_empty() {
        let Ok((rest, response)) = imap_proto::parse_response(input) else {
            // Unknown extension/status line: skip it instead of aborting the
            // whole FETCH. The next line may still contain a valid response.
            if let Some(position) = input.windows(2).position(|window| window == b"\r\n") {
                input = &input[position + 2..];
                continue;
            }
            break;
        };
        input = rest;
        let Response::Fetch(_, attributes) = response else {
            continue;
        };
        let mut fetch = RawFetch::default();
        for attribute in attributes {
            match attribute {
                AttributeValue::Uid(uid) => fetch.uid = Some(uid),
                AttributeValue::Flags(flags) => {
                    fetch.flags = flags.iter().map(|flag| flag.to_string()).collect();
                }
                AttributeValue::ModSeq(value) => fetch.modseq = Some(value),
                AttributeValue::InternalDate(value) => {
                    fetch.internal_date =
                        DateTime::parse_from_str(value, "%d-%b-%Y %H:%M:%S %z").ok();
                }
                AttributeValue::BodySection {
                    data: Some(data), ..
                }
                | AttributeValue::Rfc822(Some(data))
                | AttributeValue::Rfc822Text(Some(data)) => {
                    fetch.body = Some(data.to_vec());
                }
                _ => {}
            }
        }
        result.push(fetch);
    }
    result
}

/// Fetches message bodies in a batch, but never lets one malformed server
/// response abort the whole folder. On a parse error the batch is retried one
/// UID at a time with progressively simpler FETCH attributes.
fn fetch_batch(
    session: &mut TlsSession,
    provider: Provider,
    folder: &str,
    uids: &[u32],
) -> Vec<FetchedBody> {
    let set = join_uids(uids);
    let mut found = HashSet::new();
    let mut result = Vec::new();
    match raw_uid_fetch(session, &set, BODY_QUERY) {
        Ok(fetches) => {
            for fetch in fetches {
                let Some(uid) = fetch.uid else {
                    tracing::warn!(folder = %folder, "IMAP FETCH response without UID; ignored");
                    continue;
                };
                if let Some(body) = fetch.body {
                    found.insert(uid);
                    result.push(FetchedBody {
                        uid,
                        flags: fetch.flags,
                        internal_date: fetch.internal_date,
                        raw: body,
                    });
                } else {
                    tracing::warn!(
                        folder = %folder,
                        uid,
                        "IMAP FETCH response without body; retrying this UID individually"
                    );
                }
            }
        }
        Err(error) => {
            tracing::warn!(
                folder = %folder,
                provider = ?provider,
                uids = ?uids,
                error = %error,
                detail = %imap_error_detail(&error),
                "IMAP BODY batch fetch failed; retrying messages one by one"
            );
        }
    }

    if result.len() == uids.len() {
        result.sort_by_key(|message| message.uid);
        return result;
    }

    for uid in uids {
        if found.contains(uid) {
            continue;
        }
        match fetch_one(session, provider, folder, *uid) {
            Some(message) => {
                found.insert(*uid);
                result.push(message);
            }
            None => {
                tracing::error!(
                    folder = %folder,
                    uid,
                    "IMAP: не удалось прочитать письмо даже по одному; UID пропущен. \
                     Повторный запуск начнётся с сохранённого курсора, поэтому проверьте UID в логе."
                );
            }
        }
    }
    result.sort_by_key(|message| message.uid);
    result
}

/// A separate, minimal FETCH used when a body response had no INTERNALDATE
/// (for example after a fallback query). It is cheap and keeps Drafts sortable.
fn fetch_internal_date(session: &mut TlsSession, uid: u32) -> Option<DateTime<FixedOffset>> {
    let target = uid;
    let uid = uid.to_string();
    raw_uid_fetch(session, &uid, "(UID INTERNALDATE)")
        .ok()?
        .into_iter()
        .find(|fetch| fetch.uid.is_none() || fetch.uid == Some(target))
        .and_then(|fetch| fetch.internal_date)
}

fn fetch_one(
    session: &mut TlsSession,
    provider: Provider,
    folder: &str,
    uid: u32,
) -> Option<FetchedBody> {
    let uid_set = uid.to_string();
    for query in [
        BODY_QUERY,
        BODY_QUERY_NO_DATE,
        BODY_QUERY_MINIMAL,
        BODY_QUERY_RFC822,
    ] {
        match raw_uid_fetch(session, &uid_set, query) {
            Ok(fetches) => {
                for fetch in fetches {
                    if fetch.uid.is_some() && fetch.uid != Some(uid) {
                        continue;
                    }
                    if let Some(body) = fetch.body {
                        tracing::warn!(
                            folder = %folder,
                            uid,
                            query,
                            bytes = body.len(),
                            "IMAP: письмо прочитано упрощённым FETCH после ошибки разбора"
                        );
                        return Some(FetchedBody {
                            uid,
                            flags: fetch.flags,
                            internal_date: fetch.internal_date,
                            raw: body,
                        });
                    }
                }
                tracing::warn!(
                    folder = %folder,
                    uid,
                    query,
                    "IMAP: сервер вернул FETCH без тела письма"
                );
            }
            Err(error) => {
                tracing::warn!(
                    folder = %folder,
                    provider = ?provider,
                    uid,
                    query,
                    error = %error,
                    detail = %imap_error_detail(&error),
                    "IMAP: упрощённый FETCH тоже не разобрался"
                );
            }
        }
    }
    None
}

/// Restore target that APPENDs messages into IMAP folders. It reuses one
/// connection for the whole job and searches by Message-ID to avoid duplicates.
pub struct ImapRestoreTarget {
    provider: Provider,
    config: ImapConfig,
    username: String,
    password: SecretString,
    session: Mutex<Option<TlsSession>>,
}

impl ImapRestoreTarget {
    pub fn new(account: &Account, password: SecretString) -> Self {
        Self {
            provider: account.provider,
            config: account.imap.clone(),
            username: account.imap_username().to_string(),
            password,
            session: Mutex::new(None),
        }
    }

    async fn with_session<F, R>(&self, action: F) -> Result<R>
    where
        F: FnOnce(&mut TlsSession) -> Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let mut guard = self.session.lock().await;
        if guard.is_none() {
            let config = self.config.clone();
            let username = self.username.clone();
            let password = self.password.clone();
            let provider = self.provider;
            let session = tokio::task::spawn_blocking(move || {
                connect_session(&config, &username, &password, provider)
            })
            .await
            .map_err(join_error)??;
            *guard = Some(session);
        }
        let mut session = guard
            .take()
            .ok_or_else(|| CoreError::internal("IMAP-сессия не создана"))?;
        let (session, result) = tokio::task::spawn_blocking(move || {
            let result = action(&mut session);
            (session, result)
        })
        .await
        .map_err(join_error)?;
        if result.is_ok() {
            *guard = Some(session);
        }
        result
    }
}

#[async_trait]
impl RestoreTarget for ImapRestoreTarget {
    fn kind(&self) -> DataKind {
        DataKind::Mail
    }

    async fn probe(&self) -> Result<()> {
        let provider = self.provider;
        self.with_session(move |session| {
            session
                .noop()
                .map_err(|error| imap_error(error, provider, "Проверка IMAP"))
        })
        .await
    }

    async fn ensure_scope(&self, _scope: &str) -> Result<()> {
        Ok(())
    }

    async fn put(
        &self,
        item: &mailbackup_core::RestoreItem,
        data: &[u8],
    ) -> Result<RestoreOutcome> {
        if item.kind != DataKind::Mail {
            return Ok(RestoreOutcome::SkippedExists);
        }
        let folder = item.scope.clone();
        let payload = data.to_vec();
        let flags: Vec<imap::types::Flag<'static>> = item
            .meta
            .flags
            .iter()
            .filter(|flag| {
                !flag.eq_ignore_ascii_case("\\*")
                    && !flag.eq_ignore_ascii_case("\\Deleted")
                    && !flag.eq_ignore_ascii_case("\\Recent")
            })
            .map(|flag| parse_flag(flag))
            .collect();
        let message_id = item.meta.message_id.clone();
        let provider = self.provider;
        self.with_session(move |session| {
            // CREATE is idempotent for our purposes: "already exists" is fine.
            let _ = session.create(&folder);
            // UID SEARCH is only valid in selected state; APPEND itself does
            // not require selection, but the duplicate check does.
            session
                .select(&folder)
                .map_err(|error| imap_error(error, provider, "SELECT целевой папки"))?;
            if let Some(message_id) = message_id {
                let sanitized = message_id.replace('"', "").replace('\\', "");
                if !sanitized.is_empty() {
                    let query = format!("HEADER Message-ID \"{sanitized}\"");
                    let found = session
                        .uid_search(query)
                        .map_err(|error| imap_error(error, provider, "Поиск Message-ID"))?;
                    if !found.is_empty() {
                        return Ok(RestoreOutcome::SkippedExists);
                    }
                }
            }
            session
                .append_with_flags(&folder, &payload, &flags)
                .map_err(|error| imap_error(error, provider, "APPEND письма"))?;
            Ok(RestoreOutcome::Created)
        })
        .await
    }
}
