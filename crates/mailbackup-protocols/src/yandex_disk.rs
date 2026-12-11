use std::cmp::min;
use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::Deserialize;
use tokio_util::io::StreamReader;

use mailbackup_core::{
    safe_relative_path, Account, ArchiveEntry, BackupSource, CoreError, DataKind, EntryMeta,
    ExistingItem, ItemStatus, ProgressEvent, ProgressPhase, Provider, PutOutcome, RestoreItem,
    RestoreOutcome, RestoreTarget, Result, SecretString, SyncContext, SyncReport,
};

use crate::http::{client, http_error};

const DISK_API: &str = "https://cloud-api.yandex.net/v1/disk";

/// Yandex.Disk REST API source (OAuth token, `y0_…`). WebDAV remains the
/// generic mode; this one is faster and paginates reliably.
pub struct YandexDiskRestSource {
    token: SecretString,
    http: reqwest::Client,
    provider: Provider,
}

#[derive(Debug, Deserialize)]
struct ResourceList {
    #[serde(rename = "_embedded")]
    embedded: Option<Embedded>,
    #[serde(rename = "_meta")]
    meta: Option<Meta>,
}

#[derive(Debug, Deserialize)]
struct Embedded {
    #[serde(default)]
    items: Vec<Resource>,
}

#[derive(Debug, Deserialize)]
struct Meta {
    #[serde(default)]
    total: u64,
}

#[derive(Debug, Deserialize)]
struct Resource {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    modified: Option<String>,
    #[serde(default)]
    md5: Option<String>,
    #[serde(default)]
    mime_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DownloadLink {
    href: String,
}

impl YandexDiskRestSource {
    pub fn new(account: &Account, token: SecretString) -> Result<Self> {
        let _ = account;
        Ok(Self {
            token,
            http: client()?,
            provider: Provider::Yandex,
        })
    }

    fn get(&self, url: &str) -> reqwest::RequestBuilder {
        self.http
            .get(url)
            .bearer_auth(self.token.expose())
            .header("Accept", "application/json")
    }

    async fn list_page(&self, path: &str, offset: u64, limit: u64) -> Result<ResourceList> {
        let response = self
            .get(&format!("{DISK_API}/resources"))
            .query(&[
                ("path", path),
                ("limit", &limit.to_string()),
                ("offset", &offset.to_string()),
            ])
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(http_error(
                response.status(),
                self.provider,
                &format!("{DISK_API}/resources"),
            ));
        }
        response.json::<ResourceList>().await.map_err(|error| {
            CoreError::protocol("Yandex.Disk", format!("Разбор ответа API: {error}"))
        })
    }

    async fn walk(&self, path: &str, out: &mut Vec<(String, Resource)>, depth: u32) -> Result<()> {
        if depth > 64 {
            return Err(CoreError::protocol(
                "Yandex.Disk",
                "Слишком глубокая вложенность каталогов",
            ));
        }
        let mut offset = 0_u64;
        let limit = 1000_u64;
        loop {
            let page = self.list_page(path, offset, limit).await?;
            let Some(embedded) = page.embedded else { break };
            let count = embedded.items.len() as u64;
            for item in embedded.items {
                if item.kind == "dir" {
                    Box::pin(self.walk(&item.path, out, depth + 1)).await?;
                } else {
                    let relative = item
                        .path
                        .strip_prefix("disk:/")
                        .unwrap_or(&item.path)
                        .to_string();
                    out.push((relative, item));
                }
            }
            offset += count;
            let total = page.meta.map(|meta| meta.total).unwrap_or(0);
            if count == 0 || offset >= total || count < limit {
                break;
            }
        }
        Ok(())
    }

    async fn download_url(&self, path: &str) -> Result<String> {
        let response = self
            .get(&format!("{DISK_API}/resources/download"))
            .query(&[("path", path)])
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(http_error(
                response.status(),
                self.provider,
                &format!("{DISK_API}/resources/download"),
            ));
        }
        let link: DownloadLink = response.json().await?;
        Ok(link.href)
    }
}

#[async_trait]
impl BackupSource for YandexDiskRestSource {
    fn kind(&self) -> DataKind {
        DataKind::Files
    }

    async fn probe(&self) -> Result<()> {
        self.list_page("disk:/", 0, 1).await.map(|_| ())
    }

    async fn sync(&self, ctx: SyncContext) -> Result<SyncReport> {
        let mut resources = Vec::new();
        self.walk("disk:/", &mut resources, 0).await?;
        let existing: HashMap<String, ExistingItem> = ctx
            .sink
            .existing()
            .await?
            .into_iter()
            .map(|item| (item.remote_id.clone(), item))
            .collect();
        let repair: HashSet<&str> = ctx.repair_ids.iter().map(String::as_str).collect();
        let mut seen = HashSet::new();
        let mut report = SyncReport::default();

        for (relative, resource) in resources {
            ctx.check_cancelled()?;
            report.seen += 1;
            seen.insert(relative.clone());
            let revision = resource.md5.clone().or_else(|| resource.modified.clone());
            let needs_fetch = match existing.get(&relative) {
                Some(old) => {
                    repair.contains(relative.as_str())
                        || old.status != ItemStatus::Present
                        || (revision.is_some() && old.revision != revision)
                }
                None => true,
            };
            if !needs_fetch {
                report.skipped += 1;
                continue;
            }
            let href = self.download_url(&resource.path).await?;
            let response = self
                .http
                .get(&href)
                .header("Accept", "application/octet-stream")
                .send()
                .await?;
            if !response.status().is_success() {
                return Err(http_error(response.status(), self.provider, &href));
            }
            let size = response.content_length().or(resource.size);
            let stream = response.bytes_stream();
            let reader = StreamReader::new(stream.map(|chunk| {
                chunk.map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))
            }));
            let relative_path = format!(
                "{}/{}",
                DataKind::Files.archive_dir(),
                safe_relative_path(&relative, 64)
            );
            let modified = resource
                .modified
                .as_deref()
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                .map(|value| value.with_timezone(&chrono::Utc));
            let scope = relative
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string())
                .unwrap_or_default();
            let entry = ArchiveEntry {
                remote_id: relative.clone(),
                scope,
                relative_path,
                revision,
                modified_at: modified,
                size_bytes: size,
                meta: EntryMeta {
                    content_type: resource.mime_type.clone(),
                    ..Default::default()
                },
                search: Default::default(),
            };
            let outcome = ctx.sink.put(entry, Box::pin(reader)).await?;
            match outcome {
                PutOutcome::Written | PutOutcome::Restored => report.written += 1,
                PutOutcome::Unchanged => report.skipped += 1,
            }
            report.bytes += min(size.unwrap_or(0), u64::MAX);
            if report.seen % 20 == 0 {
                ctx.progress.emit(
                    ProgressEvent::new(&ctx.run_id, ProgressPhase::Download)
                        .account(ctx.account.id, &ctx.account.email)
                        .kind(DataKind::Files)
                        .progress(report.seen, None)
                        .message(relative),
                );
            }
        }
        report.missing = ctx.sink.mark_missing(&seen).await?;
        Ok(report)
    }
}

/// Restore files to Yandex.Disk through the REST API. Existing resources are
/// never overwritten (`overwrite=false` + metadata check).
pub struct YandexDiskRestoreTarget {
    token: SecretString,
    http: reqwest::Client,
    provider: Provider,
}

#[derive(Debug, Deserialize)]
struct UploadLink {
    href: String,
}

impl YandexDiskRestoreTarget {
    pub fn new(token: SecretString) -> Result<Self> {
        Ok(Self {
            token,
            http: client()?,
            provider: Provider::Yandex,
        })
    }

    fn request(&self, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, url)
            .bearer_auth(self.token.expose())
            .header("Accept", "application/json")
    }

    async fn ensure_dir(&self, path: &str) -> Result<()> {
        let response = self
            .request(reqwest::Method::PUT, &format!("{DISK_API}/resources"))
            .query(&[("path", path)])
            .send()
            .await?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::CONFLICT {
            Ok(())
        } else {
            Err(http_error(
                response.status(),
                self.provider,
                &format!("{DISK_API}/resources"),
            ))
        }
    }

    async fn exists(&self, path: &str) -> Result<bool> {
        let response = self
            .request(reqwest::Method::GET, &format!("{DISK_API}/resources"))
            .query(&[("path", path), ("fields", "path")])
            .send()
            .await?;
        match response.status() {
            status if status.is_success() => Ok(true),
            reqwest::StatusCode::NOT_FOUND => Ok(false),
            status => Err(http_error(
                status,
                self.provider,
                &format!("{DISK_API}/resources"),
            )),
        }
    }

    async fn upload(
        &self,
        path: &str,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<RestoreOutcome> {
        let response = self
            .request(
                reqwest::Method::GET,
                &format!("{DISK_API}/resources/upload"),
            )
            .query(&[("path", path), ("overwrite", "false")])
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::CONFLICT {
            return Ok(RestoreOutcome::SkippedExists);
        }
        if !response.status().is_success() {
            return Err(http_error(
                response.status(),
                self.provider,
                &format!("{DISK_API}/resources/upload"),
            ));
        }
        let link: UploadLink = response.json().await?;
        let upload = self
            .http
            .put(&link.href)
            .header("Content-Type", content_type)
            .body(data)
            .send()
            .await?;
        if upload.status() == reqwest::StatusCode::CONFLICT {
            return Ok(RestoreOutcome::SkippedExists);
        }
        if !upload.status().is_success() {
            return Err(http_error(upload.status(), self.provider, &link.href));
        }
        Ok(RestoreOutcome::Created)
    }
}

#[async_trait]
impl RestoreTarget for YandexDiskRestoreTarget {
    fn kind(&self) -> DataKind {
        DataKind::Files
    }

    async fn probe(&self) -> Result<()> {
        let response = self
            .request(reqwest::Method::GET, &format!("{DISK_API}/resources"))
            .query(&[("path", "disk:/"), ("limit", "1")])
            .send()
            .await?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(http_error(
                response.status(),
                self.provider,
                &format!("{DISK_API}/resources"),
            ))
        }
    }

    async fn ensure_scope(&self, scope: &str) -> Result<()> {
        let mut path = String::from("disk:");
        for segment in scope.split('/').filter(|segment| !segment.is_empty()) {
            path.push('/');
            path.push_str(segment);
            self.ensure_dir(&path).await?;
        }
        Ok(())
    }

    async fn put(&self, item: &RestoreItem, data: &[u8]) -> Result<RestoreOutcome> {
        if item.kind != DataKind::Files {
            return Ok(RestoreOutcome::SkippedExists);
        }
        let relative = item
            .relative_path
            .strip_prefix("files/")
            .unwrap_or(&item.relative_path);
        let relative = safe_relative_path(relative, 64);
        if relative.is_empty() {
            return Ok(RestoreOutcome::SkippedExists);
        }
        self.ensure_scope(&item.scope).await?;
        let path = format!("disk:/{relative}");
        if self.exists(&path).await? {
            return Ok(RestoreOutcome::SkippedExists);
        }
        let content_type = item
            .meta
            .content_type
            .clone()
            .unwrap_or_else(|| "application/octet-stream".into());
        self.upload(&path, &content_type, data.to_vec()).await
    }
}
