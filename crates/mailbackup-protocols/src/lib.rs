//! Protocol clients for MailBackup-Rust.
//!
//! Each source implements [`mailbackup_core::BackupSource`] and streams items
//! into an [`mailbackup_core::BackupSink`]. Restore targets implement the
//! opposite direction and are deliberately conservative: existing server data
//! is never deleted or overwritten.

pub mod caldav;
pub mod carddav;
pub mod dav;
pub mod http;
pub mod imap;
pub mod parsers;
pub mod webdav;
pub mod yandex_disk;

pub use caldav::{CalDavRestoreTarget, CalDavSource};
pub use carddav::{CardDavRestoreTarget, CardDavSource};
pub use dav::{DavDiscovery, DavSource};
pub use imap::{ImapRestoreTarget, ImapSource};
pub use webdav::{WebDavRestoreTarget, WebDavSource};
pub use yandex_disk::{YandexDiskRestSource, YandexDiskRestoreTarget};
