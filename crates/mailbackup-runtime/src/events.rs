use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use mailbackup_core::{DataKind, ProgressEvent, ProgressSink, RunStats, RunStatus, VerifyReport};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ServiceEvent {
    BackupProgress(ProgressEvent),
    BackupError {
        run_id: String,
        account_id: i64,
        email: String,
        kind: Option<DataKind>,
        message: String,
    },
    BackupDone {
        run_id: String,
        status: RunStatus,
        accounts_done: i64,
        accounts_failed: i64,
        stats: RunStats,
    },
    BackupAccountDone {
        run_id: String,
        account_id: i64,
        email: String,
        status: RunStatus,
        error: Option<String>,
    },
    RestoreProgress {
        job_id: String,
        current: u64,
        total: u64,
        message: Option<String>,
    },
    RestoreDone {
        job_id: String,
        status: RunStatus,
        done: i64,
        failed: i64,
        error: Option<String>,
    },
    VerifyProgress(ProgressEvent),
    VerifyDone {
        report: VerifyReport,
    },
    ScheduleTriggered {
        run_id: String,
    },
    Log {
        level: String,
        message: String,
    },
}

/// Fan-out bus consumed by Tauri (which re-emits named window events) and by
/// the CLI (which prints progress).
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<ServiceEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(16));
        Self { tx }
    }

    pub fn publish(&self, event: ServiceEvent) {
        // A missing receiver is normal (CLI backup without progress listener).
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServiceEvent> {
        self.tx.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(256)
    }
}

/// `ProgressSink` adapter that forwards everything to the event bus.
pub struct BusProgress {
    bus: EventBus,
}

impl BusProgress {
    pub fn new(bus: EventBus) -> Self {
        Self { bus }
    }

    pub fn arc(bus: EventBus) -> std::sync::Arc<dyn ProgressSink> {
        std::sync::Arc::new(Self { bus })
    }
}

impl ProgressSink for BusProgress {
    fn emit(&self, event: ProgressEvent) {
        self.bus.publish(ServiceEvent::BackupProgress(event));
    }
}

/// Same adapter for archive verification, which has its own event channel in
/// the UI (`verify://progress`).
pub struct VerifyBusProgress {
    bus: EventBus,
}

impl VerifyBusProgress {
    pub fn arc(bus: EventBus) -> std::sync::Arc<dyn ProgressSink> {
        std::sync::Arc::new(Self { bus })
    }
}

impl ProgressSink for VerifyBusProgress {
    fn emit(&self, event: ProgressEvent) {
        self.bus.publish(ServiceEvent::VerifyProgress(event));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRun {
    pub run_id: String,
    pub trigger: mailbackup_core::RunTrigger,
    pub started_at: chrono::DateTime<chrono::Utc>,
    pub account_ids: Vec<i64>,
    pub emails: Vec<String>,
    pub cancelling: bool,
}
