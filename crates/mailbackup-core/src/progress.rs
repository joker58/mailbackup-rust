use serde::{Deserialize, Serialize};

use crate::model::DataKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressPhase {
    Run,
    Account,
    Connect,
    Scan,
    Download,
    Upload,
    Verify,
    Restore,
    Done,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub run_id: String,
    pub account_id: Option<i64>,
    pub email: Option<String>,
    pub kind: Option<DataKind>,
    pub phase: ProgressPhase,
    /// Number of processed units (messages, files, contacts, events).
    pub current: u64,
    pub total: Option<u64>,
    pub message: Option<String>,
}

impl ProgressEvent {
    pub fn new(run_id: impl Into<String>, phase: ProgressPhase) -> Self {
        Self {
            run_id: run_id.into(),
            account_id: None,
            email: None,
            kind: None,
            phase,
            current: 0,
            total: None,
            message: None,
        }
    }

    pub fn account(mut self, id: i64, email: impl Into<String>) -> Self {
        self.account_id = Some(id);
        self.email = Some(email.into());
        self
    }

    pub fn kind(mut self, kind: DataKind) -> Self {
        self.kind = Some(kind);
        self
    }

    pub fn progress(mut self, current: u64, total: Option<u64>) -> Self {
        self.current = current;
        self.total = total;
        self
    }

    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

/// Synchronous, non-blocking progress receiver.
///
/// Implementations forward events to a Tauri emitter, a broadcast channel or
/// the terminal. The sink must never block the backup loop.
pub trait ProgressSink: Send + Sync {
    fn emit(&self, event: ProgressEvent);
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopProgress;

impl ProgressSink for NoopProgress {
    fn emit(&self, _event: ProgressEvent) {}
}
