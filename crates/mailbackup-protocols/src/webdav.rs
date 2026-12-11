use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use futures_util::StreamExt;
use tokio_util::io::StreamReader;
use url::Url;

use mailbackup_core::{
    safe_relative_path, Account, ArchiveEntry, BackupSource, CoreError, DataKind, EntryMeta,
    ExistingItem, ItemStatus, ProgressEvent, ProgressPhase, Provider, PutOutcome, RestoreItem,
    RestoreOutcome, RestoreTarget, Result, SecretString, SyncContext, SyncReport,
};

use crate::dav::{parse_multistatus, DavResponse};
use crate::http::{client, http_error};

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop>
    <d:resourcetype/>
    <d:getcontentlength/>
    <d:getlastmodified/>
    <d:getetag/>
    <d:getcontenttype/>
  </d:prop>
</d:propfind>"#;

#[derive(Clone)]
pub struct WebDavSource {
    provider: Provider,
    base: Url,
    username: String,
    password: SecretString,
    http: reqwest::Client,
}

impl WebDavSource {
    pub fn new(account: &Account, password: SecretString) -> Result<Self> {
        if account.webdav.url.trim().is_empty() {
            return Err(CoreError::config(
                "Не задан URL WebDAV-сервера (файлы) в настройках ящика",
            ));
        }
        let base = ensure_trailing_slash(Url::parse(account.webdav.url.trim())?);
        Ok(Self {
            provider: account.provider,
            base,
            username: account.webdav_username().to_string(),
            password,
            http: client()?,
        })
    }

    fn request(&self, method: reqwest::Method, url: &Url) -> reqwest::RequestBuilder {
        self.http
            .request(method, url.clone())
            .basic_auth(&self.username, Some(self.password.expose()))
    }

    async fn propfind(&self, url: &Url) -> Result<Vec<DavResponse>> {
        let response = self
            .request(
                reqwest::Method::from_bytes(b"PROPFIND").expect("method"),
                url,
            )
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(PROPFIND_BODY)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(http_error(response.status(), self.provider, url.as_str()));
        }
        let bytes = response.bytes().await?;
        parse_multistatus(&bytes).map_err(|error| {
            CoreError::protocol("WebDAV", format!("Разбор PROPFIND {url}: {error}"))
        })
    }

    async fn collect_files(
        &self,
        url: &Url,
        depth: u32,
        files: &mut Vec<WebDavFile>,
        visited: &mut HashSet<String>,
    ) -> Result<()> {
        if depth > 64 {
            return Err(CoreError::protocol(
                "WebDAV",
                "Слишком глубокая вложенность каталогов (возможен цикл)",
            ));
        }
        if !visited.insert(url.path().to_string()) {
            return Ok(());
        }
        let responses = self.propfind(url).await?;
        for response in responses {
            let Some(href) = response.href else { continue };
            let Ok(item_url) = url.join(&href) else {
                continue;
            };
            if item_url.path().trim_end_matches('/') == url.path().trim_end_matches('/') {
                continue;
            }
            if response.is_collection {
                Box::pin(self.collect_files(&item_url, depth + 1, files, visited)).await?;
            } else {
                let relative = relative_to_base(&self.base, &item_url)?;
                if relative.is_empty() {
                    continue;
                }
                files.push(WebDavFile {
                    url: item_url,
                    relative_path: relative,
                    etag: response
                        .etag
                        .or_else(|| response.getlastmodified.map(|date| date.to_rfc3339())),
                    size: response.size,
                    modified: response.getlastmodified,
                    content_type: response.content_type,
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct WebDavFile {
    url: Url,
    relative_path: String,
    etag: Option<String>,
    size: Option<u64>,
    modified: Option<chrono::DateTime<chrono::Utc>>,
    content_type: Option<String>,
}

#[async_trait]
impl BackupSource for WebDavSource {
    fn kind(&self) -> DataKind {
        DataKind::Files
    }

    async fn probe(&self) -> Result<()> {
        let response = self
            .request(
                reqwest::Method::from_bytes(b"PROPFIND").expect("method"),
                &self.base,
            )
            .header("Depth", "0")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(PROPFIND_BODY)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(http_error(
                response.status(),
                self.provider,
                self.base.as_str(),
            ));
        }
        Ok(())
    }

    async fn sync(&self, ctx: SyncContext) -> Result<SyncReport> {
        let existing: HashMap<String, ExistingItem> = ctx
            .sink
            .existing()
            .await?
            .into_iter()
            .map(|item| (item.remote_id.clone(), item))
            .collect();
        let repair: HashSet<&str> = ctx.repair_ids.iter().map(String::as_str).collect();
        let mut files = Vec::new();
        let mut visited = HashSet::new();
        self.collect_files(&self.base, 0, &mut files, &mut visited)
            .await?;

        let mut seen = HashSet::new();
        let mut report = SyncReport::default();
        for file in files {
            ctx.check_cancelled()?;
            report.seen += 1;
            seen.insert(file.relative_path.clone());
            let needs_fetch = match existing.get(&file.relative_path) {
                Some(old) => {
                    repair.contains(file.relative_path.as_str())
                        || old.status != ItemStatus::Present
                        || (file.etag.is_some() && old.revision != file.etag)
                }
                None => true,
            };
            if !needs_fetch {
                report.skipped += 1;
                continue;
            }
            let response = self.request(reqwest::Method::GET, &file.url).send().await?;
            if !response.status().is_success() {
                return Err(http_error(
                    response.status(),
                    self.provider,
                    file.url.as_str(),
                ));
            }
            let content_length = response.content_length().or(file.size);
            let stream = response.bytes_stream();
            let reader = StreamReader::new(stream.map(|chunk| {
                chunk.map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))
            }));
            let relative_path = format!(
                "{}/{}",
                DataKind::Files.archive_dir(),
                safe_relative_path(&file.relative_path, 64)
            );
            let scope = parent_scope(&file.relative_path);
            let entry = ArchiveEntry {
                remote_id: file.relative_path.clone(),
                scope,
                relative_path,
                revision: file.etag,
                modified_at: file.modified,
                size_bytes: content_length,
                meta: EntryMeta {
                    content_type: file.content_type,
                    ..Default::default()
                },
                search: Default::default(),
            };
            let outcome = ctx.sink.put(entry, Box::pin(reader)).await?;
            match outcome {
                PutOutcome::Written | PutOutcome::Restored => report.written += 1,
                PutOutcome::Unchanged => report.skipped += 1,
            }
            report.bytes += content_length.unwrap_or(0);
            if report.seen % 20 == 0 {
                ctx.progress.emit(
                    ProgressEvent::new(&ctx.run_id, ProgressPhase::Download)
                        .account(ctx.account.id, &ctx.account.email)
                        .kind(DataKind::Files)
                        .progress(report.seen, None)
                        .message(file.relative_path),
                );
            }
        }
        report.missing = ctx.sink.mark_missing(&seen).await?;
        Ok(report)
    }
}

pub struct WebDavRestoreTarget {
    provider: Provider,
    base: Url,
    username: String,
    password: SecretString,
    http: reqwest::Client,
}

impl WebDavRestoreTarget {
    pub fn new(
        base: &str,
        username: &str,
        password: SecretString,
        provider: Provider,
    ) -> Result<Self> {
        Ok(Self {
            provider,
            base: ensure_trailing_slash(Url::parse(base)?),
            username: username.to_string(),
            password,
            http: client()?,
        })
    }

    fn request(&self, method: reqwest::Method, url: &Url) -> reqwest::RequestBuilder {
        self.http
            .request(method, url.clone())
            .basic_auth(&self.username, Some(self.password.expose()))
    }

    async fn mkcol(&self, url: &Url) -> Result<()> {
        let response = self
            .request(reqwest::Method::from_bytes(b"MKCOL").expect("method"), url)
            .send()
            .await?;
        if !response.status().is_success()
            && response.status() != reqwest::StatusCode::METHOD_NOT_ALLOWED
        {
            return Err(http_error(response.status(), self.provider, url.as_str()));
        }
        Ok(())
    }

    async fn ensure_parents(&self, url: &Url) -> Result<()> {
        let relative = url
            .path()
            .strip_prefix(self.base.path())
            .unwrap_or(url.path())
            .trim_start_matches('/');
        let segments: Vec<&str> = relative
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect();
        if segments.len() <= 1 {
            return Ok(());
        }
        let mut current = self.base.clone();
        for segment in segments.iter().take(segments.len() - 1) {
            current = current.join(&format!("{segment}/"))?;
            self.mkcol(&current).await?;
        }
        Ok(())
    }
}

#[async_trait]
impl RestoreTarget for WebDavRestoreTarget {
    fn kind(&self) -> DataKind {
        DataKind::Files
    }

    async fn probe(&self) -> Result<()> {
        let response = self
            .request(
                reqwest::Method::from_bytes(b"PROPFIND").expect("method"),
                &self.base,
            )
            .header("Depth", "0")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(PROPFIND_BODY)
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(http_error(
                response.status(),
                self.provider,
                self.base.as_str(),
            ));
        }
        Ok(())
    }

    async fn ensure_scope(&self, scope: &str) -> Result<()> {
        if scope.trim().is_empty() {
            return Ok(());
        }
        let mut url = self.base.clone();
        for segment in scope.split('/').filter(|segment| !segment.is_empty()) {
            url = url.join(&format!("{}/", encode_segment(segment)))?;
            self.mkcol(&url).await?;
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
        let segments: Vec<&str> = relative
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect();
        if segments.is_empty() {
            return Ok(RestoreOutcome::SkippedExists);
        }
        let mut url = self.base.clone();
        for (index, segment) in segments.iter().enumerate() {
            let suffix = if index + 1 == segments.len() {
                encode_segment(segment)
            } else {
                format!("{}/", encode_segment(segment))
            };
            url = url.join(&suffix)?;
        }
        self.ensure_parents(&url).await?;
        match self.request(reqwest::Method::HEAD, &url).send().await {
            Ok(response) if response.status().is_success() => {
                return Ok(RestoreOutcome::SkippedExists)
            }
            Ok(response)
                if response.status() == reqwest::StatusCode::NOT_FOUND
                    || response.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED => {}
            Ok(response) => return Err(http_error(response.status(), self.provider, url.as_str())),
            Err(error) => return Err(error.into()),
        }
        let content_type = item
            .meta
            .content_type
            .clone()
            .unwrap_or_else(|| "application/octet-stream".into());
        let response = self
            .request(reqwest::Method::PUT, &url)
            .header("Content-Type", content_type)
            .header("If-None-Match", "*")
            .body(data.to_vec())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::PRECONDITION_FAILED {
            return Ok(RestoreOutcome::SkippedExists);
        }
        if !response.status().is_success() {
            return Err(http_error(response.status(), self.provider, url.as_str()));
        }
        Ok(RestoreOutcome::Created)
    }
}

fn relative_to_base(base: &Url, item: &Url) -> Result<String> {
    let base_path = base.path().trim_end_matches('/');
    let item_path = item.path();
    let relative = item_path.strip_prefix(base_path).unwrap_or(item_path);
    let relative = percent_decode(relative.trim_start_matches('/'));
    Ok(relative.trim_end_matches('/').to_string())
}

fn parent_scope(relative: &str) -> String {
    relative
        .rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_default()
}

fn percent_decode(value: &str) -> String {
    percent_encoding::percent_decode_str(value)
        .decode_utf8_lossy()
        .to_string()
}

fn encode_segment(value: &str) -> String {
    use percent_encoding::{AsciiSet, CONTROLS};
    const SET: &AsciiSet = &CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'#')
        .add(b'%')
        .add(b'/')
        .add(b':')
        .add(b'<')
        .add(b'>')
        .add(b'?')
        .add(b'[')
        .add(b'\\')
        .add(b']')
        .add(b'^')
        .add(b'`')
        .add(b'{')
        .add(b'|')
        .add(b'}');
    percent_encoding::utf8_percent_encode(value, SET).to_string()
}

fn ensure_trailing_slash(mut url: Url) -> Url {
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    url
}
