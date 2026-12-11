use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Controls what happens to data that disappeared from the server and to old
/// archive versions. The default is conservative: nothing is ever deleted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RetentionPolicy {
    /// `None` (default) keeps data that was deleted on the server forever.
    /// `Some(days)` removes it from the archive after the grace period.
    #[serde(default)]
    pub deleted_remote_days: Option<u32>,
    /// How many historical versions of a changed Disk file to keep.
    #[serde(default = "default_versions")]
    pub keep_file_versions: u32,
    /// How many dated snapshots (manifests) to keep per account.
    #[serde(default = "default_snapshots")]
    pub keep_snapshots: u32,
}

fn default_versions() -> u32 {
    3
}

fn default_snapshots() -> u32 {
    10
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            deleted_remote_days: None,
            keep_file_versions: default_versions(),
            keep_snapshots: default_snapshots(),
        }
    }
}

impl RetentionPolicy {
    pub fn should_purge_deleted(&self, deleted_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
        match self.deleted_remote_days {
            None => false,
            Some(days) => {
                let age = now.signed_duration_since(deleted_at);
                age.num_days() >= i64::from(days)
            }
        }
    }

    /// Number of versions to retain *besides* the current one.
    pub fn versions_to_keep(&self) -> usize {
        self.keep_file_versions as usize
    }

    pub fn snapshots_to_keep(&self) -> usize {
        self.keep_snapshots.max(1) as usize
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPlan {
    /// Archive-relative paths to delete because the item was removed remotely
    /// longer than the grace period ago.
    pub expired_paths: Vec<String>,
    /// Version paths to delete after trimming file history.
    pub expired_versions: Vec<String>,
    /// Snapshot ids to delete.
    pub expired_snapshots: Vec<String>,
}

impl CleanupPlan {
    pub fn is_empty(&self) -> bool {
        self.expired_paths.is_empty()
            && self.expired_versions.is_empty()
            && self.expired_snapshots.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn default_never_deletes_remote_items() {
        let policy = RetentionPolicy::default();
        let now = Utc::now();
        assert!(!policy.should_purge_deleted(now - Duration::days(3650), now));
    }

    #[test]
    fn purge_respects_grace_period() {
        let policy = RetentionPolicy {
            deleted_remote_days: Some(7),
            ..Default::default()
        };
        let now = Utc::now();
        assert!(!policy.should_purge_deleted(now - Duration::days(6), now));
        assert!(policy.should_purge_deleted(now - Duration::days(8), now));
    }

    #[test]
    fn versions_and_snapshots_are_sane() {
        let policy = RetentionPolicy {
            keep_file_versions: 5,
            keep_snapshots: 0,
            ..Default::default()
        };
        assert_eq!(policy.versions_to_keep(), 5);
        assert_eq!(policy.snapshots_to_keep(), 1);
    }
}
