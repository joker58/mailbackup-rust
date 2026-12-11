use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{ArchiveItem, EntryMeta, RestoreItem};

pub const SNAPSHOT_FORMAT_VERSION: u32 = 1;

/// `manifest.json` inside `_meta/snapshots/<date>/`. It is deliberately
/// self-contained: a snapshot can be restored on another machine without the
/// SQLite database (the files themselves are referenced by relative path).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotManifest {
    pub version: u32,
    pub run_id: String,
    pub account_id: i64,
    pub account_email: String,
    pub created_at: DateTime<Utc>,
    pub items: Vec<SnapshotItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotItem {
    pub kind: crate::model::DataKind,
    pub remote_id: String,
    pub scope: String,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: i64,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub meta: EntryMeta,
}

impl SnapshotManifest {
    pub fn new(
        run_id: impl Into<String>,
        account_id: i64,
        account_email: impl Into<String>,
        items: Vec<SnapshotItem>,
    ) -> Self {
        Self {
            version: SNAPSHOT_FORMAT_VERSION,
            run_id: run_id.into(),
            account_id,
            account_email: account_email.into(),
            created_at: Utc::now(),
            items,
        }
    }

    pub fn total_bytes(&self) -> i64 {
        self.items.iter().map(|item| item.size_bytes).sum()
    }
}

impl SnapshotItem {
    pub fn from_archive_item(item: &ArchiveItem) -> Self {
        Self {
            kind: item.kind,
            remote_id: item.remote_id.clone(),
            scope: item.scope.clone(),
            relative_path: item.relative_path.clone(),
            sha256: item.sha256.clone(),
            size_bytes: item.size_bytes,
            revision: item.revision.clone(),
            meta: item.meta.clone(),
        }
    }

    pub fn into_restore_item(self, account_id: i64) -> RestoreItem {
        RestoreItem {
            account_id,
            kind: self.kind,
            remote_id: self.remote_id,
            scope: self.scope,
            relative_path: self.relative_path,
            sha256: self.sha256,
            size_bytes: self.size_bytes,
            meta: self.meta,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DataKind;

    #[test]
    fn manifest_roundtrip_keeps_metadata() {
        let manifest = SnapshotManifest::new(
            "run-1",
            1,
            "user@example.org",
            vec![SnapshotItem {
                kind: DataKind::Mail,
                remote_id: "INBOX/1".into(),
                scope: "INBOX".into(),
                relative_path: "mail/INBOX/1_hello.eml".into(),
                sha256: "abc".into(),
                size_bytes: 10,
                revision: None,
                meta: EntryMeta {
                    folder: Some("INBOX".into()),
                    uid: Some(1),
                    flags: vec!["\\Seen".into()],
                    ..Default::default()
                },
            }],
        );
        let json = serde_json::to_string(&manifest).expect("serialize");
        let parsed: SnapshotManifest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.version, SNAPSHOT_FORMAT_VERSION);
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].meta.uid, Some(1));
        assert_eq!(parsed.total_bytes(), 10);
    }
}
