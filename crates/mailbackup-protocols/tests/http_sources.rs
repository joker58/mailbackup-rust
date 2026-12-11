//! Wiremock-based tests for the HTTP protocol clients. They exercise real
//! discovery, PROPFIND/REPORT parsing and streaming into a fake backup sink.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use mailbackup_core::{
    Account, ArchiveEntry, BackupSink, BackupSource, ByteStream, DataKind, DavConfig, ExistingItem,
    FilesMode, ImapConfig, NoopProgress, Provider, PutOutcome, Result, SecretString, SyncContext,
    SyncState, WebDavConfig,
};
use mailbackup_protocols::{CalDavSource, WebDavSource};

#[derive(Default)]
struct TestSink {
    entries: Mutex<Vec<(ArchiveEntry, Vec<u8>)>>,
}

#[async_trait]
impl BackupSink for TestSink {
    async fn begin(&self) -> Result<()> {
        Ok(())
    }

    async fn put(&self, entry: ArchiveEntry, mut data: ByteStream) -> Result<PutOutcome> {
        let mut bytes = Vec::new();
        data.read_to_end(&mut bytes).await?;
        self.entries.lock().expect("lock").push((entry, bytes));
        Ok(PutOutcome::Written)
    }

    async fn existing(&self) -> Result<Vec<ExistingItem>> {
        Ok(Vec::new())
    }

    async fn finish(&self) -> Result<()> {
        Ok(())
    }
}

struct MemoryState;

#[async_trait]
impl SyncState for MemoryState {
    async fn get_cursor(&self, _kind: DataKind, _scope: &str) -> Result<Option<serde_json::Value>> {
        Ok(None)
    }

    async fn set_cursor(
        &self,
        _kind: DataKind,
        _scope: &str,
        _cursor: &serde_json::Value,
    ) -> Result<()> {
        Ok(())
    }

    async fn list_cursors(&self, _kind: DataKind) -> Result<HashMap<String, serde_json::Value>> {
        Ok(HashMap::new())
    }

    async fn clear(&self, _kind: DataKind) -> Result<()> {
        Ok(())
    }
}

fn account(webdav_url: String, caldav_url: String) -> Account {
    Account {
        id: 1,
        email: "user@example.org".into(),
        display_name: None,
        provider: Provider::Generic,
        enabled: true,
        imap: ImapConfig::default(),
        webdav: WebDavConfig {
            url: webdav_url,
            username: None,
        },
        files_mode: FilesMode::WebDav,
        caldav: DavConfig { url: caldav_url },
        carddav: DavConfig::default(),
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    }
}

fn context(account: Account, sink: Arc<TestSink>) -> SyncContext {
    SyncContext {
        run_id: "test-run".into(),
        account,
        sink,
        state: Arc::new(MemoryState),
        progress: Arc::new(NoopProgress),
        cancel: CancellationToken::new(),
        repair_ids: Vec::new(),
    }
}

#[tokio::test]
async fn webdav_lists_and_streams_files() {
    let server = MockServer::start().await;
    let root = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">
      <d:response><d:href>/dav/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
      <d:response><d:href>/dav/folder/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
    </d:multistatus>"#;
    let folder = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">
      <d:response><d:href>/dav/folder/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
      <d:response><d:href>/dav/folder/file.txt</d:href><d:propstat><d:prop>
        <d:resourcetype/><d:getcontentlength>5</d:getcontentlength><d:getetag>"v1"</d:getetag>
      </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
    </d:multistatus>"#;

    Mock::given(method("PROPFIND"))
        .and(path("/dav/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(root))
        .mount(&server)
        .await;
    Mock::given(method("PROPFIND"))
        .and(path("/dav/folder/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(folder))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/dav/folder/file.txt"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"hello"))
        .mount(&server)
        .await;

    let account = account(format!("{}/dav/", server.uri()), String::new());
    let source = WebDavSource::new(&account, SecretString::new("app-password")).expect("source");
    let sink = Arc::new(TestSink::default());
    let report = source
        .sync(context(account, sink.clone()))
        .await
        .expect("sync");
    assert_eq!(report.written, 1);
    let entries = sink.entries.lock().expect("lock");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0.relative_path, "files/folder/file.txt");
    assert_eq!(entries[0].1, b"hello");
}

#[tokio::test]
async fn caldav_discovers_and_downloads_events() {
    let server = MockServer::start().await;
    let base = format!("{}/", server.uri());
    let principal = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/</d:href><d:propstat><d:prop>
      <d:current-user-principal><d:href>/principals/u/</d:href></d:current-user-principal>
      </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
    let home = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/principals/u/</d:href><d:propstat><d:prop>
      <c:calendar-home-set><d:href>/calendars/u/</d:href></c:calendar-home-set>
      </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
    let collections = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
      <d:response><d:href>/calendars/u/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
      <d:response><d:href>/calendars/u/main/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype><d:displayname>Main</d:displayname><d:getetag>"c1"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
    </d:multistatus>"#;
    let report = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/calendars/u/main/event1.ics</d:href><d:propstat><d:prop><d:getetag>"e1"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:event-1@example.org\r\nSUMMARY:Meeting\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    Mock::given(method("PROPFIND"))
        .and(path("/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(principal))
        .mount(&server)
        .await;
    Mock::given(method("PROPFIND"))
        .and(path("/principals/u/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(home))
        .mount(&server)
        .await;
    Mock::given(method("PROPFIND"))
        .and(path("/calendars/u/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(collections))
        .mount(&server)
        .await;
    Mock::given(method("REPORT"))
        .and(path("/calendars/u/main/"))
        .respond_with(ResponseTemplate::new(207).set_body_string(report))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/u/main/event1.ics"))
        .respond_with(ResponseTemplate::new(200).set_body_string(ics))
        .mount(&server)
        .await;

    let account = account(String::new(), base);
    let source =
        CalDavSource::calendar(&account, SecretString::new("app-password")).expect("source");
    assert_eq!(source.kind(), DataKind::Calendar);
    let sink = Arc::new(TestSink::default());
    let report = source
        .sync(context(account, sink.clone()))
        .await
        .expect("sync");
    assert_eq!(report.written, 1);
    let entries = sink.entries.lock().expect("lock");
    assert_eq!(
        entries[0].0.relative_path,
        "calendar/Main/event-1@example.org.ics"
    );
    assert!(entries[0]
        .1
        .windows(12)
        .any(|window| window == b"BEGIN:VEVENT"));
    assert_eq!(entries[0].0.revision.as_deref(), Some("\"e1\""));
    assert_eq!(entries[0].0.meta.calendar_name.as_deref(), Some("Main"));
}
