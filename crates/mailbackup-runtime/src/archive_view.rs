use base64::Engine;
use mail_parser::MessageParser;
use rand::RngCore;

use crate::service::AppService;
use mailbackup_core::{
    ArchiveAttachment, ArchiveExport, ArchiveExportRequest, ArchiveFolderSummary,
    ArchiveMessageDetail, ArchiveQuery, ArchiveSearchPage, CoreError, DataKind, Result,
    SearchDocument, SecretKey, SecretKind, SecretString,
};
use mailbackup_storage::account_root;

fn attachment_name(index: usize, part: &mail_parser::MessagePart<'_>) -> String {
    part.attachment_name()
        .filter(|name| !name.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("attachment-{index}"))
}

fn content_type(part: &mail_parser::MessagePart<'_>) -> String {
    part.content_type()
        .map(|value| match value.subtype() {
            Some(subtype) => format!("{}/{}", value.ctype(), subtype),
            None => value.ctype().to_string(),
        })
        .unwrap_or_else(|| "application/octet-stream".to_string())
}

fn safe_filename(value: &str, fallback: &str) -> String {
    let name = mailbackup_core::safe_segment(value, 80);
    if name.is_empty() {
        fallback.to_string()
    } else {
        name
    }
}

fn search_document(message: &mail_parser::Message<'_>) -> SearchDocument {
    let mut body = message
        .text_bodies()
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();
    if body.is_empty() {
        if let Some(preview) = message.body_preview(500_000) {
            body = preview.trim().to_string();
        }
    }
    SearchDocument {
        subject: message.subject().map(str::to_string),
        from: message.from().map(format_addresses),
        to: message.to().map(format_addresses),
        sent_at: message
            .date()
            .and_then(|date| chrono::DateTime::from_timestamp(date.to_timestamp(), 0)),
        body: (!body.is_empty()).then_some(body),
        has_attachments: message.attachments().next().is_some(),
    }
}

fn format_addresses(list: mail_parser::AddressList<'_>) -> String {
    list.mailboxes()
        .filter_map(|mailbox| mailbox.address().map(str::to_string))
        .collect::<Vec<_>>()
        .join(", ")
}

impl AppService {
    pub async fn archive_key(&self) -> Result<Option<mailbackup_storage::codec::ArchiveKey>> {
        let key = SecretKey::new(0, SecretKind::Archive);
        let Some(value) = (match self.secrets.get(&key).await {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(%error, "Ключ шифрования архива недоступен");
                return Ok(None);
            }
        }) else {
            return Ok(None);
        };
        let bytes = hex::decode(value.expose())
            .map_err(|_| CoreError::config("Некорректный ключ шифрования архива"))?;
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| CoreError::config("Некорректная длина ключа шифрования архива"))?;
        Ok(Some(key))
    }

    pub async fn ensure_archive_key(&self) -> Result<mailbackup_storage::codec::ArchiveKey> {
        let key = SecretKey::new(0, SecretKind::Archive);
        if let Some(value) = self.secrets.get(&key).await? {
            let bytes = hex::decode(value.expose())
                .map_err(|_| CoreError::config("Некорректный ключ шифрования архива"))?;
            return bytes
                .try_into()
                .map_err(|_| CoreError::config("Некорректная длина ключа шифрования архива"));
        }
        let mut raw = [0_u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut raw);
        self.secrets
            .set(&key, &SecretString::new(hex::encode(raw)))
            .await?;
        tracing::warn!("Создан ключ шифрования архива; сделайте резервную копию keychain");
        Ok(raw)
    }

    pub async fn archive_folders(
        &self,
        account_id: i64,
        kind: DataKind,
    ) -> Result<Vec<ArchiveFolderSummary>> {
        self.db.archive_folders(account_id, kind).await
    }

    pub async fn archive_search(&self, query: ArchiveQuery) -> Result<ArchiveSearchPage> {
        self.db.archive_search(&query).await
    }

    async fn archive_bytes(&self, account_id: i64, relative_path: &str) -> Result<Vec<u8>> {
        let account = self
            .db
            .get_account(account_id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("Ящик #{account_id}")))?;
        let settings = self.settings().await;
        let root = account_root(&settings.archive_dir, &account);
        if !tokio::fs::try_exists(root.join(relative_path))
            .await
            .unwrap_or(false)
        {
            if let Err(error) = self.s3_ensure_local(account_id, relative_path).await {
                tracing::warn!(%error, "Не удалось скачать файл из S3");
            }
        }
        let key = self.archive_key().await?;
        mailbackup_storage::codec::read_archive_file(&root, relative_path, key.as_ref()).await
    }

    pub async fn archive_message(
        &self,
        account_id: i64,
        remote_id: &str,
    ) -> Result<ArchiveMessageDetail> {
        let item = self
            .db
            .archive_summary(account_id, remote_id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("Письмо {remote_id}")))?;
        let raw = self.archive_bytes(account_id, &item.relative_path).await?;
        let message = MessageParser::default()
            .parse(&raw)
            .ok_or_else(|| CoreError::protocol("ARCHIVE", "Не удалось разобрать .eml из архива"))?;
        let text = message
            .text_bodies()
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
        let html = message.body_html(0).map(|value| value.into_owned());
        let attachments = message
            .attachments()
            .enumerate()
            .map(|(index, part)| ArchiveAttachment {
                index,
                name: attachment_name(index, &part),
                content_type: content_type(&part),
                size: part.decoded_len(),
            })
            .collect();
        Ok(ArchiveMessageDetail {
            subject: message.subject().map(str::to_string),
            from: message.from().map(|list| {
                list.mailboxes()
                    .filter_map(|mailbox| mailbox.address().map(str::to_string))
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
            to: message.to().map(|list| {
                list.mailboxes()
                    .filter_map(|mailbox| mailbox.address().map(str::to_string))
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
            date: message
                .date()
                .and_then(|date| chrono::DateTime::from_timestamp(date.to_timestamp(), 0)),
            text: (!text.is_empty()).then_some(text),
            html,
            attachments,
            item,
        })
    }

    pub async fn archive_attachment(
        &self,
        account_id: i64,
        remote_id: &str,
        attachment_index: usize,
    ) -> Result<Vec<u8>> {
        let item = self
            .db
            .archive_summary(account_id, remote_id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("Письмо {remote_id}")))?;
        let raw = self.archive_bytes(account_id, &item.relative_path).await?;
        let message = MessageParser::default()
            .parse(&raw)
            .ok_or_else(|| CoreError::protocol("ARCHIVE", "Не удалось разобрать .eml из архива"))?;
        let part = message
            .attachments()
            .nth(attachment_index)
            .ok_or_else(|| CoreError::NotFound(format!("Вложение #{attachment_index}")))?;
        Ok(part.decoded().into_owned())
    }

    pub async fn reindex_archive(&self, account_id: i64) -> Result<u64> {
        let account = self
            .db
            .get_account(account_id)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("Ящик #{account_id}")))?;
        let settings = self.settings().await;
        let root = account_root(&settings.archive_dir, &account);
        let key = self.archive_key().await?;
        let items = self.db.list_items(account_id, None, true).await?;
        let mut indexed = 0_u64;
        for item in items {
            let mut document = if item.kind == DataKind::Mail {
                match mailbackup_storage::codec::read_archive_file(
                    &root,
                    &item.relative_path,
                    key.as_ref(),
                )
                .await
                {
                    Ok(raw) => match MessageParser::default().parse(&raw) {
                        Some(message) => search_document(&message),
                        None => SearchDocument::default(),
                    },
                    Err(error) => {
                        tracing::warn!(remote_id = %item.remote_id, %error, "reindex: message unreadable");
                        SearchDocument::default()
                    }
                }
            } else {
                SearchDocument {
                    subject: item.relative_path.rsplit('/').next().map(str::to_string),
                    body: Some(item.scope.clone()),
                    ..Default::default()
                }
            };
            if document.sent_at.is_none() {
                document.sent_at = Some(item.first_seen_at);
            }
            self.db
                .upsert_search(account_id, item.kind, item.id, &document)
                .await?;
            indexed += 1;
        }
        tracing::info!(account = %account.email, indexed, "archive search reindexed");
        Ok(indexed)
    }

    pub async fn archive_set_legal_hold(
        &self,
        account_id: i64,
        remote_ids: &[String],
        hold: bool,
    ) -> Result<u64> {
        self.db.set_legal_hold(account_id, remote_ids, hold).await
    }

    pub async fn archive_export(&self, request: ArchiveExportRequest) -> Result<ArchiveExport> {
        if request.remote_ids.is_empty() {
            return Err(CoreError::invalid("Не выбрано ни одного объекта"));
        }
        let selected: std::collections::HashSet<&str> =
            request.remote_ids.iter().map(String::as_str).collect();
        let mut items = self
            .db
            .list_items(request.account_id, None, false)
            .await?
            .into_iter()
            .filter(|item| selected.contains(item.remote_id.as_str()))
            .collect::<Vec<_>>();
        if items.is_empty() {
            return Err(CoreError::NotFound("Выбранные объекты не найдены".into()));
        }
        let format = request.format.to_ascii_lowercase();
        let (filename, mime, bytes) = match format.as_str() {
            "eml" => {
                if items.len() != 1 {
                    return Err(CoreError::invalid(
                        "Для формата EML выберите одно письмо; для нескольких используйте MBOX",
                    ));
                }
                let item = &items[0];
                let bytes = self
                    .archive_bytes(request.account_id, &item.relative_path)
                    .await?;
                let name = item
                    .meta
                    .subject
                    .as_deref()
                    .map(|subject| safe_filename(subject, "message"))
                    .unwrap_or_else(|| "message".to_string());
                (format!("{name}.eml"), "message/rfc822", bytes)
            }
            "mbox" => {
                items.retain(|item| item.kind == DataKind::Mail);
                if items.is_empty() {
                    return Err(CoreError::invalid("Для MBOX не выбрано ни одного письма"));
                }
                let mut output = Vec::new();
                for item in &items {
                    let raw = self
                        .archive_bytes(request.account_id, &item.relative_path)
                        .await?;
                    let envelope = item
                        .meta
                        .subject
                        .as_deref()
                        .unwrap_or("MailBackup-Rust archive");
                    output.extend_from_slice(
                        format!(
                            "From {} {}\n",
                            safe_filename(envelope, "mail"),
                            item.remote_id
                        )
                        .as_bytes(),
                    );
                    output.extend_from_slice(&raw);
                    if !output.ends_with(b"\n") {
                        output.push(b'\n');
                    }
                    output.push(b'\n');
                }
                ("mailbackup.mbox".to_string(), "application/mbox", output)
            }
            "vcf" | "ics" => {
                let kind = if format == "vcf" {
                    DataKind::Contacts
                } else {
                    DataKind::Calendar
                };
                items.retain(|item| item.kind == kind);
                if items.is_empty() {
                    return Err(CoreError::invalid(format!(
                        "Для {} не выбрано объектов нужного типа",
                        format.to_uppercase()
                    )));
                }
                let mut output = Vec::new();
                for item in &items {
                    let raw = self
                        .archive_bytes(request.account_id, &item.relative_path)
                        .await?;
                    output.extend_from_slice(&raw);
                    output.push(b'\n');
                }
                let ext = if format == "vcf" { "vcf" } else { "ics" };
                let mime = if format == "vcf" {
                    "text/vcard"
                } else {
                    "text/calendar"
                };
                (format!("mailbackup.{ext}"), mime, output)
            }
            "raw" => {
                if items.len() != 1 {
                    return Err(CoreError::invalid("Для raw выберите один файл"));
                }
                let item = &items[0];
                let bytes = self
                    .archive_bytes(request.account_id, &item.relative_path)
                    .await?;
                let name = item
                    .relative_path
                    .rsplit('/')
                    .next()
                    .map(|name| safe_filename(name, "file"))
                    .unwrap_or_else(|| "file".to_string());
                (name, "application/octet-stream", bytes)
            }
            _ => return Err(CoreError::invalid("Неизвестный формат экспорта")),
        };
        Ok(ArchiveExport {
            filename,
            mime: mime.to_string(),
            base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
    }
}
