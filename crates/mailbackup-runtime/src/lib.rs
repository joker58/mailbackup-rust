//! Application service shared by the Tauri desktop app and the headless CLI.
//!
//! The service owns the SQLite database, the selected secret backend, the
//! backup/restore/verify engines and the in-process scheduler. Tauri commands
//! and clap subcommands are thin wrappers around these methods.

mod applock;
pub mod archive_view;
pub mod csv;
pub mod disk;
pub mod events;
pub mod logging;
pub mod notify;
pub mod oauth;
pub mod oauth_client;
pub mod os_schedule;
pub mod paths;
pub mod restore;
mod run_lock;
pub mod run_report;
pub mod s3;
pub mod service;
pub mod verify;

pub use csv::{accounts_template, restore_template, ImportReport, ImportRow, RestoreRow};
pub use events::{ActiveRun, EventBus, ServiceEvent};
pub use logging::{init_logging, latest_log};
pub use paths::AppPaths;
pub use service::AppService;

// Re-export the domain vocabulary commonly needed by frontends.
pub use mailbackup_core::{
    Account, AccountDraft, AccountId, AccountStatus, AccountView, AppInfo, BackupRun, DataKind,
    RunDetails, RunStatus, RunTrigger, Settings, Snapshot, TestResult, VerifyReport,
};
