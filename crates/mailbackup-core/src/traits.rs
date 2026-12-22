use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use tokio::io::AsyncRead;
use tokio_util::sync::CancellationToken;

use crate::error::Result;
use crate::model::{Account, DataKind, EntryMeta, SearchDocument};
use crate::progress::ProgressSink;

/// Owned, boxed byte stream. Sources stream large messages and files instead
/// of buffering them completely in memory.
pub type ByteStream = Pin<Box<dyn AsyncRead + Send>>;

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    /// Stable protocol identifier: `folder/uid`, WebDAV href, CalDAV href…
    pub remote_id: String,
    /// Folder / calendar / address book the item belongs to.
    pub scope: String,
    /// Path relative to `<archive>/<account>/`.
    pub relative_path: String,
    /// ETag, Last-Modified or content hash when the protocol provides one.
    pub revision: Option<String>,
    pub modified_at: Option<DateTime<Utc>>,
    pub size_bytes: Option<u64>,
    pub meta: EntryMeta,
    /// Text and headers used by the archive search index. Kept separate from
    /// `meta` so full message bodies never end up in snapshot manifests.
    pub search: SearchDocument,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PutOutcome {
    Written,
    Unchanged,
    Restored,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreOutcome {
    Created,
    SkippedExists,
}

#[derive(Debug, Clone)]
pub struct ExistingItem {
    pub remote_id: String,
    pub revision: Option<String>,
    pub sha256: String,
    pub relative_path: String,
    pub status: crate::model::ItemStatus,
}

#[derive(Debug, Clone, Default)]
pub struct SyncReport {
    pub seen: u64,
    pub written: u64,
    pub updated: u64,
    pub skipped: u64,
    pub missing: u64,
    pub bytes: u64,
}

/// Everything a protocol source needs for one account/kind sync.
///
/// The struct owns its fields so it can be moved into `spawn_blocking`
/// closures without lifetime gymnastics.
pub struct SyncContext {
    pub run_id: String,
    pub account: Account,
    pub sink: Arc<dyn BackupSink>,
    pub state: Arc<dyn SyncState>,
    pub progress: Arc<dyn ProgressSink>,
    pub cancel: CancellationToken,
    /// Items marked as corrupt/missing by the verifier. Sources must re-fetch
    /// these even if their UID/ETag did not change.
    pub repair_ids: Vec<String>,
}

/// In-memory view of the unique Gmail messages already stored for an account.
///
/// `canonical_remote_ids` contains the remote ids of all present canonical
/// mail rows. It lets the IMAP worker backfill `X-GM-MSGID` values only for
/// rows that actually exist in its current folder.
#[derive(Debug, Clone, Default)]
pub struct GmailDedupeIndex {
    pub by_msgid: HashMap<u64, String>,
    pub canonical_remote_ids: HashSet<String>,
    /// Present canonical items whose `X-GM-MSGID` has not been persisted yet.
    pub missing_msgid: HashSet<String>,
}

impl SyncContext {
    pub fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn check_cancelled(&self) -> Result<()> {
        if self.cancelled() {
            Err(crate::error::CoreError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// A protocol client able to enumerate and stream one kind of data.
#[async_trait]
pub trait BackupSource: Send + Sync {
    fn kind(&self) -> DataKind;

    /// Cheap login/authorization check used by the "Проверить" UI action.
    async fn probe(&self) -> Result<()>;

    /// Full or incremental synchronization.
    ///
    /// Implementations should be resumable: every successfully written item is
    /// committed by the sink before the source advances its cursor. If the
    /// process dies, the next run simply re-reads a small overlap; the sink
    /// deduplicates by content hash.
    async fn sync(&self, ctx: SyncContext) -> Result<SyncReport>;
}

/// Durable archive destination for one account and one data kind.
#[async_trait]
pub trait BackupSink: Send + Sync {
    async fn begin(&self) -> Result<()>;

    async fn put(&self, entry: ArchiveEntry, data: ByteStream) -> Result<PutOutcome>;

    /// Refresh flags/metadata for an item that did not need re-downloading.
    async fn update_meta(&self, _remote_id: &str, _meta: &EntryMeta) -> Result<()> {
        Ok(())
    }

    /// Refresh only the IMAP flags of an already stored message.
    async fn update_flags(&self, _remote_id: &str, _flags: &[String]) -> Result<()> {
        Ok(())
    }

    /// Batch form of [`BackupSink::update_flags`] for servers that return
    /// many flag records in one FETCH response. Stores may override this to
    /// avoid one database round-trip per message.
    async fn update_flags_batch(&self, updates: &[(String, Vec<String>)]) -> Result<()> {
        for (remote_id, flags) in updates {
            self.update_flags(remote_id, flags).await?;
        }
        Ok(())
    }

    /// Load the Gmail message-id index used to avoid downloading the same
    /// message again when Gmail exposes it in another folder/label.
    async fn gmail_dedupe_index(&self) -> Result<GmailDedupeIndex> {
        Ok(GmailDedupeIndex::default())
    }

    /// Persist Gmail message ids learned for already archived canonical items.
    async fn set_gmail_msgids(&self, _updates: &[(String, u64)]) -> Result<()> {
        Ok(())
    }

    /// Record additional Gmail folders/labels for existing canonical items.
    /// Tuple: (canonical remote_id, folder, known Gmail message id).
    async fn add_mail_folders(&self, _updates: &[(String, String, Option<u64>)]) -> Result<()> {
        Ok(())
    }

    /// Mark previously stored items that were absent from a complete remote
    /// enumeration. Returns the number of affected rows.
    async fn mark_missing(&self, _seen_remote_ids: &HashSet<String>) -> Result<u64> {
        Ok(0)
    }

    /// Snapshot of the current index, used by ETag-based protocols.
    async fn existing(&self) -> Result<Vec<ExistingItem>>;

    /// Flush metadata, per-account checksum file and journal.
    async fn finish(&self) -> Result<()>;
}

/// Resumable cursor storage (IMAP UIDVALIDITY/UID, CalDAV sync token, …).
#[async_trait]
pub trait SyncState: Send + Sync {
    async fn get_cursor(&self, kind: DataKind, scope: &str) -> Result<Option<Value>>;

    async fn set_cursor(&self, kind: DataKind, scope: &str, cursor: &Value) -> Result<()>;

    async fn list_cursors(
        &self,
        kind: DataKind,
    ) -> Result<std::collections::HashMap<String, Value>>;

    async fn clear(&self, kind: DataKind) -> Result<()>;
}

/// Read side of an archive (current state or a dated snapshot).
#[async_trait]
pub trait ArchiveReader: Send + Sync {
    async fn list(&self, snapshot_id: Option<&str>) -> Result<Vec<crate::model::RestoreItem>>;

    async fn read(&self, item: &crate::model::RestoreItem) -> Result<Vec<u8>>;
}

/// Write side of a restore operation (IMAP server, DAV collection, disk).
#[async_trait]
pub trait RestoreTarget: Send + Sync {
    fn kind(&self) -> DataKind;

    async fn probe(&self) -> Result<()>;

    async fn ensure_scope(&self, scope: &str) -> Result<()>;

    /// Restore one item. Implementations must be idempotent and must never
    /// delete or overwrite existing server data.
    async fn put(&self, item: &crate::model::RestoreItem, data: &[u8]) -> Result<RestoreOutcome>;
}

#[async_trait]
pub trait Notifier: Send + Sync {
    async fn notify(&self, subject: &str, body: &str) -> Result<()>;

    /// Send a message with both a plain-text and an HTML representation.
    /// Notifiers that only support plain text keep working via the default.
    async fn notify_html(&self, subject: &str, plain: &str, html: &str) -> Result<()> {
        let _ = html;
        self.notify(subject, plain).await
    }
}
