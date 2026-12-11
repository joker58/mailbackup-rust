//! Storage layer: SQLite metadata database, open archive writer, checksums,
//! snapshots and integrity verification.

pub mod accounts;
pub mod archive;
pub mod atomic;
pub mod checksum;
pub mod codec;
pub mod db;
pub mod items;
pub mod restore;
pub mod retention;
pub mod runs;
pub mod search;
pub mod settings;
pub mod snapshots;
pub mod state;
pub mod verify;

pub use archive::{account_root, ArchiveSink};
pub use checksum::{write_account_checksums, write_kind_checksums};
pub use db::Database;
pub use items::{ChecksumRow, ItemUpsert, NewItem};
pub use restore::{new_restore_job, ArchiveStore};
pub use snapshots::{read_manifest, SnapshotService};
pub use state::DbSyncState;
pub use verify::VerifyService;
