use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use quick_xml::events::Event;
use quick_xml::Reader;
use tokio::sync::Mutex;
use url::Url;

use mailbackup_core::{
    calendar_path, contact_path, safe_segment, Account, ArchiveEntry, BackupSource, CoreError,
    DataKind, EntryMeta, ExistingItem, ItemStatus, ProgressEvent, ProgressPhase, Provider,
    PutOutcome, RestoreItem, RestoreOutcome, RestoreTarget, Result, SecretString, SyncContext,
    SyncReport,
};

use crate::http::{client, http_error};
use crate::parsers::{extract_uid, validate_ics, validate_vcf};

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav">
  <d:prop>
    <d:displayname/>
    <d:resourcetype/>
    <d:getetag/>
    <d:getcontentlength/>
    <d:getlastmodified/>
    <d:current-user-principal/>
    <c:calendar-home-set/>
    <card:addressbook-home-set/>
  </d:prop>
</d:propfind>"#;

const CALENDAR_QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"/></c:filter>
</c:calendar-query>"#;

const ADDRESSBOOK_QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:addressbook-query xmlns:d="DAV:">
  <d:prop><d:getetag/></d:prop>
  <d:filter/>
</d:addressbook-query>"#;

#[derive(Debug, Clone, Default)]
pub struct DavResponse {
    pub href: Option<String>,
    pub status: Option<u16>,
    pub etag: Option<String>,
    pub displayname: Option<String>,
    pub is_collection: bool,
    pub is_calendar: bool,
    pub is_addressbook: bool,
    pub calendar_home: Option<String>,
    pub addressbook_home: Option<String>,
    pub principal: Option<String>,
    pub size: Option<u64>,
    pub getlastmodified: Option<chrono::DateTime<chrono::Utc>>,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DavCollection {
    pub href: Url,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct DavItem {
    pub href: Url,
    pub remote_id: String,
    pub etag: Option<String>,
}

#[derive(Clone)]
pub struct DavDiscovery {
    http: reqwest::Client,
    pub base: Url,
    username: String,
    password: SecretString,
    pub provider: Provider,
}

impl DavDiscovery {
    pub fn new(
        base: Url,
        username: impl Into<String>,
        password: SecretString,
        provider: Provider,
    ) -> Result<Self> {
        Ok(Self {
            http: client()?,
            base,
            username: username.into(),
            password,
            provider,
        })
    }

    fn request(&self, method: reqwest::Method, url: &Url) -> reqwest::RequestBuilder {
        self.http
            .request(method, url.clone())
            .basic_auth(&self.username, Some(self.password.expose()))
    }

    async fn propfind(&self, url: &Url, depth: &str, body: &str) -> Result<Vec<DavResponse>> {
        let response = self
            .request(
                reqwest::Method::from_bytes(b"PROPFIND").expect("method"),
                url,
            )
            .header("Depth", depth)
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await?;
        self.parse_response(response, url).await
    }

    async fn report(&self, url: &Url, body: &str) -> Result<Vec<DavResponse>> {
        let response = self
            .request(reqwest::Method::from_bytes(b"REPORT").expect("method"), url)
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await?;
        self.parse_response(response, url).await
    }

    async fn parse_response(
        &self,
        response: reqwest::Response,
        url: &Url,
    ) -> Result<Vec<DavResponse>> {
        let status = response.status();
        tracing::debug!(
            provider = ?self.provider,
            url = %url,
            status = status.as_u16(),
            "DAV response"
        );
        if !status.is_success() {
            return Err(http_error(status, self.provider, url.as_str()));
        }
        let bytes = response.bytes().await?;
        let parsed = parse_multistatus(&bytes).map_err(|error| {
            CoreError::protocol(
                "DAV",
                format!("Не удалось разобрать XML-ответ {url}: {error}"),
            )
        })?;
        for item in &parsed {
            tracing::debug!(
                href = ?item.href,
                status = ?item.status,
                calendar = item.is_calendar,
                addressbook = item.is_addressbook,
                displayname = ?item.displayname,
                calendar_home = ?item.calendar_home,
                addressbook_home = ?item.addressbook_home,
                principal = ?item.principal,
                "DAV multistatus entry"
            );
        }
        Ok(parsed)
    }

    pub async fn get(&self, url: &Url) -> Result<reqwest::Response> {
        let response = self.request(reqwest::Method::GET, url).send().await?;
        if !response.status().is_success() {
            return Err(http_error(response.status(), self.provider, url.as_str()));
        }
        Ok(response)
    }

    pub async fn head(&self, url: &Url) -> Result<reqwest::StatusCode> {
        let response = self.request(reqwest::Method::HEAD, url).send().await?;
        Ok(response.status())
    }

    pub async fn put(&self, url: &Url, content_type: &str, body: Vec<u8>) -> Result<bool> {
        let response = self
            .request(reqwest::Method::PUT, url)
            .header("Content-Type", content_type)
            .header("If-None-Match", "*")
            .body(body)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::PRECONDITION_FAILED {
            return Ok(false);
        }
        if !response.status().is_success() {
            return Err(http_error(response.status(), self.provider, url.as_str()));
        }
        Ok(true)
    }

    pub async fn mkcol(&self, url: &Url, body: &str) -> Result<()> {
        let response = self
            .request(reqwest::Method::from_bytes(b"MKCOL").expect("method"), url)
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await?;
        if !response.status().is_success()
            && response.status() != reqwest::StatusCode::METHOD_NOT_ALLOWED
        {
            return Err(http_error(response.status(), self.provider, url.as_str()));
        }
        Ok(())
    }

    /// Resolves the collection home (calendar-home-set / addressbook-home-set).
    pub async fn home(&self, kind: DataKind) -> Result<Url> {
        let well_known = if kind == DataKind::Calendar {
            ".well-known/caldav"
        } else {
            ".well-known/carddav"
        };
        let mut discovery_url = self.base.clone();
        let mut responses = Vec::new();
        for candidate in [self.base.join(well_known)?, self.base.clone()] {
            match self.propfind(&candidate, "0", PROPFIND_BODY).await {
                Ok(found) => {
                    if !found.is_empty() {
                        discovery_url = candidate;
                        responses = found;
                        break;
                    }
                }
                Err(error) => {
                    tracing::info!(url = %candidate, %error, "DAV discovery PROPFIND failed");
                }
            }
        }
        tracing::info!(
            url = %discovery_url,
            responses = responses.len(),
            "DAV discovery PROPFIND"
        );
        let base = discovery_url;
        let principal = responses
            .iter()
            .find_map(|response| response.principal.clone())
            .map(|href| base.join(&href))
            .transpose()?;
        if let Some(principal) = principal {
            tracing::info!(principal = %principal, "DAV principal");
            if let Ok(responses) = self.propfind(&principal, "0", PROPFIND_BODY).await {
                let home = if kind == DataKind::Calendar {
                    responses
                        .iter()
                        .find_map(|response| response.calendar_home.clone())
                } else {
                    responses
                        .iter()
                        .find_map(|response| response.addressbook_home.clone())
                };
                if let Some(home) = home {
                    let home = base.join(&home)?;
                    tracing::info!(home = %home, "DAV home");
                    return Ok(home);
                }
            }
        }
        tracing::info!(url = %base, "DAV home fallback to discovery URL");
        Ok(base)
    }

    pub async fn collections(&self, kind: DataKind) -> Result<Vec<DavCollection>> {
        let home = self.home(kind).await?;
        let mut collections = Vec::new();
        if let Ok(responses) = self.propfind(&home, "1", PROPFIND_BODY).await {
            for response in &responses {
                let matches = match kind {
                    DataKind::Calendar => response.is_calendar,
                    DataKind::Contacts => response.is_addressbook,
                    _ => false,
                };
                if !matches {
                    continue;
                }
                if let Some(href) = &response.href {
                    if let Ok(url) = home.join(href) {
                        collections.push(DavCollection {
                            name: response
                                .displayname
                                .clone()
                                .filter(|name| !name.trim().is_empty())
                                .unwrap_or_else(|| collection_name(&url, kind)),
                            href: ensure_dir(url),
                        });
                    }
                }
            }
        }

        if collections.is_empty() {
            // Base URL may point directly at a collection.
            if let Ok(responses) = self.propfind(&home, "0", PROPFIND_BODY).await {
                for response in &responses {
                    let matches = match kind {
                        DataKind::Calendar => response.is_calendar,
                        DataKind::Contacts => response.is_addressbook,
                        _ => false,
                    };
                    if matches {
                        if let Some(href) = &response.href {
                            if let Ok(url) = home.join(href) {
                                collections.push(DavCollection {
                                    name: response
                                        .displayname
                                        .clone()
                                        .unwrap_or_else(|| collection_name(&url, kind)),
                                    href: ensure_dir(url),
                                });
                            }
                        }
                    }
                }
            }
        }

        if collections.is_empty() {
            let message = if kind == DataKind::Contacts && matches!(self.provider, Provider::MailRu)
            {
                format!(
                    "На сервере {} не найдено адресных книг. Создайте отдельный \
                     пароль приложения с типом CardDAV (телефон должен быть привязан) \
                     и укажите его в поле «Пароль контактов».",
                    self.base
                )
            } else {
                format!(
                    "Не удалось найти {} на сервере {}. Проверьте URL и пароль приложения.",
                    if kind == DataKind::Calendar {
                        "календари"
                    } else {
                        "адресные книги"
                    },
                    self.base
                )
            };
            return Err(CoreError::protocol("DAV", message));
        }
        collections.sort_by(|a, b| a.name.cmp(&b.name));
        collections.dedup_by(|a, b| a.href == b.href);
        Ok(collections)
    }

    pub async fn list_items(
        &self,
        kind: DataKind,
        collection: &DavCollection,
    ) -> Result<Vec<DavItem>> {
        let body = if kind == DataKind::Calendar {
            CALENDAR_QUERY
        } else {
            ADDRESSBOOK_QUERY
        };
        let responses = match self.report(&collection.href, body).await {
            Ok(responses) => responses,
            Err(error) => {
                // Some lightweight DAV servers do not implement REPORT.
                // PROPFIND Depth: 1 returns the same href + getetag set.
                tracing::warn!(%error, "DAV REPORT не поддерживается, используется PROPFIND");
                self.propfind(&collection.href, "1", PROPFIND_BODY).await?
            }
        };
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        for response in responses {
            if response
                .status
                .is_some_and(|status| !(200..300).contains(&status))
            {
                continue;
            }
            let Some(href) = response.href else { continue };
            let Ok(url) = collection.href.join(&href) else {
                continue;
            };
            if same_url(&url, &collection.href) {
                continue;
            }
            let remote_id = url.path().to_string();
            if !seen.insert(remote_id.clone()) {
                continue;
            }
            items.push(DavItem {
                href: url,
                remote_id,
                etag: response.etag,
            });
        }
        Ok(items)
    }
}

pub struct DavSource {
    kind: DataKind,
    discovery: DavDiscovery,
}

impl DavSource {
    pub fn for_account(kind: DataKind, account: &Account, password: SecretString) -> Result<Self> {
        let raw = match kind {
            DataKind::Calendar => &account.caldav.url,
            DataKind::Contacts => &account.carddav.url,
            _ => {
                return Err(CoreError::invalid(
                    "DAV-источник поддерживает только календарь и контакты",
                ))
            }
        };
        if raw.trim().is_empty() {
            return Err(CoreError::config(
                "Не задан URL CalDAV/CardDAV-сервера в настройках ящика",
            ));
        }
        let base = ensure_dir(Url::parse(raw)?);
        Ok(Self {
            kind,
            discovery: DavDiscovery::new(base, &account.email, password, account.provider)?,
        })
    }

    pub fn calendar(account: &Account, password: SecretString) -> Result<Self> {
        Self::for_account(DataKind::Calendar, account, password)
    }

    pub fn contacts(account: &Account, password: SecretString) -> Result<Self> {
        Self::for_account(DataKind::Contacts, account, password)
    }
}

#[async_trait]
impl BackupSource for DavSource {
    fn kind(&self) -> DataKind {
        self.kind
    }

    async fn probe(&self) -> Result<()> {
        self.discovery.collections(self.kind).await.map(|_| ())
    }

    async fn sync(&self, ctx: SyncContext) -> Result<SyncReport> {
        let collections = self.discovery.collections(self.kind).await?;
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

        for collection in &collections {
            ctx.check_cancelled()?;
            let items = self.discovery.list_items(self.kind, collection).await?;
            for item in items {
                ctx.check_cancelled()?;
                report.seen += 1;
                seen.insert(item.remote_id.clone());
                let needs_fetch = match existing.get(&item.remote_id) {
                    Some(old) => {
                        repair.contains(item.remote_id.as_str())
                            || old.status != ItemStatus::Present
                            || old.revision != item.etag
                    }
                    None => true,
                };
                if !needs_fetch {
                    report.skipped += 1;
                    continue;
                }

                let response = self.discovery.get(&item.href).await?;
                let bytes = response.bytes().await?;
                let text = String::from_utf8_lossy(&bytes);
                let uid = match self.kind {
                    DataKind::Calendar => {
                        validate_ics(&text)?;
                        extract_uid(&text)
                    }
                    DataKind::Contacts => {
                        validate_vcf(&text)?;
                        extract_uid(&text)
                    }
                    _ => None,
                }
                .filter(|uid| !uid.trim().is_empty())
                .unwrap_or_else(|| {
                    item.href
                        .path_segments()
                        .and_then(|mut segments| segments.next_back())
                        .unwrap_or("item")
                        .trim_end_matches(".ics")
                        .trim_end_matches(".vcf")
                        .to_string()
                });
                let relative_path = match self.kind {
                    DataKind::Calendar => calendar_path(&collection.name, &uid),
                    DataKind::Contacts => contact_path(&uid),
                    _ => unreachable!(),
                };
                let entry = ArchiveEntry {
                    remote_id: item.remote_id.clone(),
                    scope: collection.name.clone(),
                    relative_path,
                    revision: item.etag.clone(),
                    modified_at: None,
                    size_bytes: Some(bytes.len() as u64),
                    meta: EntryMeta {
                        calendar_name: (self.kind == DataKind::Calendar)
                            .then(|| collection.name.clone()),
                        addressbook_name: (self.kind == DataKind::Contacts)
                            .then(|| collection.name.clone()),
                        content_type: Some(if self.kind == DataKind::Calendar {
                            "text/calendar".into()
                        } else {
                            "text/vcard".into()
                        }),
                        ..Default::default()
                    },
                    search: Default::default(),
                };
                let outcome = ctx
                    .sink
                    .put(entry, Box::pin(std::io::Cursor::new(bytes.to_vec())))
                    .await?;
                match outcome {
                    PutOutcome::Written | PutOutcome::Restored => report.written += 1,
                    PutOutcome::Unchanged => report.skipped += 1,
                }
                report.bytes += bytes.len() as u64;
                if report.seen % 10 == 0 {
                    ctx.progress.emit(
                        ProgressEvent::new(&ctx.run_id, ProgressPhase::Download)
                            .account(ctx.account.id, &ctx.account.email)
                            .kind(self.kind)
                            .progress(report.seen, None)
                            .message(format!("{}/{}", collection.name, uid)),
                    );
                }
            }
        }
        report.missing = ctx.sink.mark_missing(&seen).await?;
        Ok(report)
    }
}

/// Restore target for CalDAV/CardDAV. Uses HEAD-before-PUT so existing server
/// objects are never overwritten.
pub struct DavRestoreTarget {
    kind: DataKind,
    discovery: DavDiscovery,
    scopes: Mutex<HashMap<String, Url>>,
}

impl DavRestoreTarget {
    pub fn for_account(kind: DataKind, account: &Account, password: SecretString) -> Result<Self> {
        let source = DavSource::for_account(kind, account, password)?;
        Ok(Self {
            kind,
            discovery: source.discovery,
            scopes: Mutex::new(HashMap::new()),
        })
    }

    pub fn calendar(account: &Account, password: SecretString) -> Result<Self> {
        Self::for_account(DataKind::Calendar, account, password)
    }

    pub fn contacts(account: &Account, password: SecretString) -> Result<Self> {
        Self::for_account(DataKind::Contacts, account, password)
    }

    async fn create_collection(&self, scope: &str) -> Result<Url> {
        let home = self.discovery.home(self.kind).await?;
        let segment = encode_segment(&safe_segment(scope, 80));
        let url = home.join(&format!("{segment}/"))?;
        let resource_type = if self.kind == DataKind::Calendar {
            "<d:collection/><c:calendar/>"
        } else {
            "<d:collection/><card:addressbook/>"
        };
        let escaped = escape_xml(scope);
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<d:mkcol xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav">
  <d:set><d:prop><d:resourcetype>{resource_type}</d:resourcetype><d:displayname>{escaped}</d:displayname></d:prop></d:set>
</d:mkcol>"#
        );
        self.discovery.mkcol(&url, &body).await?;
        Ok(url)
    }
}

#[async_trait]
impl RestoreTarget for DavRestoreTarget {
    fn kind(&self) -> DataKind {
        self.kind
    }

    async fn probe(&self) -> Result<()> {
        self.discovery.collections(self.kind).await.map(|_| ())
    }

    async fn ensure_scope(&self, scope: &str) -> Result<()> {
        let mut scopes = self.scopes.lock().await;
        if scopes.contains_key(scope) {
            return Ok(());
        }
        let collections = self.discovery.collections(self.kind).await?;
        if let Some(collection) = collections
            .iter()
            .find(|collection| collection.name == scope)
        {
            scopes.insert(scope.to_string(), collection.href.clone());
            return Ok(());
        }
        let url = self.create_collection(scope).await?;
        scopes.insert(scope.to_string(), url);
        Ok(())
    }

    async fn put(&self, item: &RestoreItem, data: &[u8]) -> Result<RestoreOutcome> {
        if item.kind != self.kind {
            return Ok(RestoreOutcome::SkippedExists);
        }
        self.ensure_scope(&item.scope).await?;
        let href = {
            let scopes = self.scopes.lock().await;
            scopes
                .get(&item.scope)
                .cloned()
                .ok_or_else(|| CoreError::internal("Коллекция не подготовлена"))?
        };
        let uid = match self.kind {
            DataKind::Calendar => extract_uid(&String::from_utf8_lossy(data)),
            DataKind::Contacts => extract_uid(&String::from_utf8_lossy(data)),
            _ => None,
        }
        .or_else(|| {
            item.relative_path.rsplit('/').next().map(|name| {
                name.trim_end_matches(".ics")
                    .trim_end_matches(".vcf")
                    .to_string()
            })
        })
        .unwrap_or_else(|| "item".into());
        let extension = if self.kind == DataKind::Calendar {
            "ics"
        } else {
            "vcf"
        };
        let url = href.join(&format!(
            "{}.{extension}",
            encode_segment(&safe_segment(&uid, 80))
        ))?;

        match self.discovery.head(&url).await {
            Ok(status) if status.is_success() => return Ok(RestoreOutcome::SkippedExists),
            Ok(status)
                if status == reqwest::StatusCode::NOT_FOUND
                    || status == reqwest::StatusCode::METHOD_NOT_ALLOWED => {}
            Ok(status) => return Err(http_error(status, self.discovery.provider, url.as_str())),
            Err(error) => return Err(error),
        }

        let content_type = if self.kind == DataKind::Calendar {
            "text/calendar; charset=utf-8"
        } else {
            "text/vcard; charset=utf-8"
        };
        let created = self
            .discovery
            .put(&url, content_type, data.to_vec())
            .await?;
        Ok(if created {
            RestoreOutcome::Created
        } else {
            RestoreOutcome::SkippedExists
        })
    }
}

fn collection_name(url: &Url, kind: DataKind) -> String {
    url.path_segments()
        .and_then(|mut segments| segments.next_back())
        .filter(|name| !name.is_empty())
        .map(percent_decode)
        .unwrap_or_else(|| {
            if kind == DataKind::Calendar {
                "Calendar".into()
            } else {
                "Contacts".into()
            }
        })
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

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn same_url(a: &Url, b: &Url) -> bool {
    a.path().trim_end_matches('/') == b.path().trim_end_matches('/')
}

fn ensure_dir(mut url: Url) -> Url {
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    const MULTISTATUS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/calendars/user/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/></d:resourcetype>
        <d:displayname>Календарь</d:displayname>
        <c:calendar-home-set><d:href>/calendars/user/</d:href></c:calendar-home-set>
        <d:current-user-principal><d:href>/principals/user/</d:href></d:current-user-principal>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
  <d:response>
    <d:href>/calendars/user/main/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
        <d:displayname>Основной</d:displayname>
        <d:getetag>"abc"</d:getetag>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
  <d:response>
    <d:href>/calendars/user/main/event.ics</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype/>
        <d:getetag>"etag-1"</d:getetag>
        <d:getcontentlength>128</d:getcontentlength>
        <d:getlastmodified>Mon, 15 Jun 2026 10:00:00 GMT</d:getlastmodified>
        <d:getcontenttype>text/calendar; charset=utf-8</d:getcontenttype>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    #[test]
    fn parses_calendar_multistatus() {
        let responses = parse_multistatus(MULTISTATUS.as_bytes()).expect("parse");
        assert_eq!(responses.len(), 3);
        assert_eq!(responses[0].principal.as_deref(), Some("/principals/user/"));
        assert_eq!(
            responses[0].calendar_home.as_deref(),
            Some("/calendars/user/")
        );
        assert!(responses[1].is_calendar);
        assert_eq!(responses[1].displayname.as_deref(), Some("Основной"));
        assert_eq!(responses[2].etag.as_deref(), Some("\"etag-1\""));
        assert_eq!(responses[2].size, Some(128));
        assert_eq!(responses[2].content_type.as_deref(), Some("text/calendar"));
        assert!(responses[2].getlastmodified.is_some());
    }

    #[test]
    fn detects_addressbook() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav">
          <d:response><d:href>/addressbooks/u/contacts/</d:href><d:propstat><d:prop>
            <d:resourcetype><d:collection/><card:addressbook/></d:resourcetype>
            <d:displayname>Контакты</d:displayname>
          </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
        </d:multistatus>"#;
        let responses = parse_multistatus(xml.as_bytes()).expect("parse");
        assert!(responses[0].is_addressbook);
        assert_eq!(responses[0].displayname.as_deref(), Some("Контакты"));
    }
}

/// Minimal WebDAV multistatus parser sufficient for PROPFIND/REPORT responses.
pub fn parse_multistatus(xml: &[u8]) -> std::result::Result<Vec<DavResponse>, quick_xml::Error> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut responses = Vec::new();
    let mut current: Option<DavResponse> = None;
    let mut stack: Vec<String> = Vec::new();
    let mut text_target: Option<String> = None;
    let mut text = String::new();
    let mut text_stack: Vec<String> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(element) => {
                let name = local_name(&element);
                if name == "response" {
                    current = Some(DavResponse::default());
                }
                match name.as_str() {
                    "href" | "status" | "getetag" | "displayname" | "getcontentlength"
                    | "getlastmodified" | "getcontenttype" => {
                        text_target = Some(name.clone());
                        text.clear();
                        text_stack = stack.clone();
                        text_stack.push(name.clone());
                    }
                    "collection" => {
                        if let Some(response) = current.as_mut() {
                            response.is_collection = true;
                        }
                    }
                    "calendar" => {
                        if let Some(response) = current.as_mut() {
                            response.is_calendar = true;
                        }
                    }
                    "addressbook" => {
                        if let Some(response) = current.as_mut() {
                            response.is_addressbook = true;
                        }
                    }
                    _ => {}
                }
                stack.push(name);
            }
            Event::Empty(element) => {
                let name = local_name(&element);
                if let Some(response) = current.as_mut() {
                    match name.as_str() {
                        "collection" => response.is_collection = true,
                        "calendar" => response.is_calendar = true,
                        "addressbook" => response.is_addressbook = true,
                        _ => {}
                    }
                }
            }
            Event::Text(value) => {
                if text_target.is_some() {
                    text.push_str(&value.unescape().unwrap_or_default());
                }
            }
            Event::End(element) => {
                let name = local_name_end(&element);
                if let (Some(target), Some(response)) = (text_target.take(), current.as_mut()) {
                    if target == name {
                        let value = text.trim().to_string();
                        if target == "href" {
                            if text_stack.iter().any(|item| item == "calendar-home-set") {
                                response.calendar_home = Some(value);
                            } else if text_stack.iter().any(|item| item == "addressbook-home-set") {
                                response.addressbook_home = Some(value);
                            } else if text_stack
                                .iter()
                                .any(|item| item == "current-user-principal")
                            {
                                response.principal = Some(value);
                            } else if response.href.is_none() {
                                response.href = Some(value);
                            }
                        } else if target == "getetag" {
                            response.etag = Some(value);
                        } else if target == "displayname" {
                            response.displayname = Some(value);
                        } else if target == "getcontentlength" {
                            response.size = value.parse().ok();
                        } else if target == "getlastmodified" {
                            response.getlastmodified = chrono::DateTime::parse_from_rfc2822(&value)
                                .ok()
                                .map(|date| date.with_timezone(&chrono::Utc))
                                .or_else(|| {
                                    chrono::DateTime::parse_from_rfc3339(&value)
                                        .ok()
                                        .map(|date| date.with_timezone(&chrono::Utc))
                                });
                        } else if target == "getcontenttype" {
                            response.content_type =
                                Some(value.split(';').next().unwrap_or(&value).trim().to_string());
                        } else if target == "status" {
                            if let Some(code) = parse_status_code(&value) {
                                if response.status.is_none() || (200..300).contains(&code) {
                                    response.status = Some(code);
                                }
                            }
                        }
                    }
                }
                if name == "response" {
                    if let Some(response) = current.take() {
                        if response.href.is_some() {
                            responses.push(response);
                        }
                    }
                }
                stack.pop();
                if stack.is_empty() {
                    text_target = None;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(responses)
}

fn local_name(element: &quick_xml::events::BytesStart<'_>) -> String {
    String::from_utf8_lossy(element.local_name().as_ref()).to_ascii_lowercase()
}

fn local_name_end(element: &quick_xml::events::BytesEnd<'_>) -> String {
    String::from_utf8_lossy(element.local_name().as_ref()).to_ascii_lowercase()
}

fn parse_status_code(value: &str) -> Option<u16> {
    value
        .split_whitespace()
        .find_map(|part| part.parse::<u16>().ok())
}
