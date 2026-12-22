//! Domain layer for MailBackup-Rust.
//!
//! This crate intentionally has no dependency on Tauri, SQLite or any network
//! protocol. It defines the vocabulary shared by the storage, protocol and
//! application layers:
//!
//! * account / run / archive data structures;
//! * the [`BackupSource`], [`BackupSink`], [`SyncState`], [`RestoreTarget`],
//!   [`SecretStore`] and [`Notifier`] traits;
//! * retention policies, archive path rules and the schedule calculator.

pub mod error;
pub mod gmail;
pub mod manifest;
pub mod model;
pub mod policy;
pub mod progress;
pub mod schedule;
pub mod secret;
pub mod slug;
pub mod traits;

pub use error::{CoreError, Result};
pub use gmail::{gmail_folder_priority, is_gmail_duplicate_virtual_folder};
pub use manifest::{SnapshotItem, SnapshotManifest, SNAPSHOT_FORMAT_VERSION};
pub use model::*;
pub use policy::{CleanupPlan, RetentionPolicy};
pub use progress::{NoopProgress, ProgressEvent, ProgressPhase, ProgressSink};
pub use schedule::next_occurrence;
pub use secret::{SecretKey, SecretKind, SecretStatus, SecretStore, SecretString};
pub use slug::{
    account_dir_name, calendar_path, contact_path, mail_path, safe_relative_path, safe_segment,
    slugify, truncate_chars,
};
pub use traits::{
    ArchiveEntry, ArchiveReader, BackupSink, BackupSource, ByteStream, ExistingItem,
    GmailDedupeIndex, Notifier, PutOutcome, RestoreOutcome, RestoreTarget, SyncContext, SyncReport,
    SyncState,
};

/// Default SMTP port for implicit TLS.
pub const DEFAULT_SMTPS_PORT: u16 = 465;
