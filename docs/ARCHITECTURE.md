# MailBackup-Rust Architecture

## 1. Layers and dependencies

```
ui (Svelte 5 + TS)
  │  invoke / listen
  ▼
src-tauri (Tauri v2)
  │  commands, events, plugins
  ▼
mailbackup-runtime (AppService)
  ├── mailbackup-core        models, traits, policies, scheduling
  ├── mailbackup-storage     SQLite, archive, checksums, snapshots, verify
  ├── mailbackup-protocols   IMAP, WebDAV, CalDAV, CardDAV, Disk REST
  └── mailbackup-crypto      keyring / encrypted vault
        │
        └── mailbackup-cli   the same AppService without a GUI
```

Dependencies point inward: `core` knows nothing about Tauri, SQLite, or the
network. `storage` and `protocols` depend on `core`. `runtime` is the only place
where all implementations meet. `src-tauri` and `cli` are thin adapters.

## 2. Key traits (`mailbackup-core`)

```rust
#[async_trait]
pub trait BackupSource: Send + Sync {
    fn kind(&self) -> DataKind;
    async fn probe(&self) -> Result<()>;
    async fn sync(&self, ctx: SyncContext) -> Result<SyncReport>;
}

#[async_trait]
pub trait BackupSink: Send + Sync {
    async fn begin(&self) -> Result<()>;
    async fn put(&self, entry: ArchiveEntry, data: ByteStream) -> Result<PutOutcome>;
    async fn update_meta(&self, remote_id: &str, meta: &EntryMeta) -> Result<()>;
    async fn update_flags(&self, remote_id: &str, flags: &[String]) -> Result<()>;
    async fn mark_missing(&self, seen: &HashSet<String>) -> Result<u64>;
    async fn existing(&self) -> Result<Vec<ExistingItem>>;
    async fn finish(&self) -> Result<()>;
}

#[async_trait]
pub trait SyncState: Send + Sync {
    async fn get_cursor(&self, kind: DataKind, scope: &str) -> Result<Option<Value>>;
    async fn set_cursor(&self, kind: DataKind, scope: &str, cursor: &Value) -> Result<()>;
    async fn list_cursors(&self, kind: DataKind) -> Result<HashMap<String, Value>>;
    async fn clear(&self, kind: DataKind) -> Result<()>;
}

#[async_trait]
pub trait RestoreTarget: Send + Sync {
    fn kind(&self) -> DataKind;
    async fn probe(&self) -> Result<()>;
    async fn ensure_scope(&self, scope: &str) -> Result<()>;
    async fn put(&self, item: &RestoreItem, data: &[u8]) -> Result<RestoreOutcome>;
}

#[async_trait]
pub trait SecretStore: Send + Sync {
    fn backend_name(&self) -> &'static str;
    async fn set(&self, key: &SecretKey, value: &SecretString) -> Result<()>;
    async fn get(&self, key: &SecretKey) -> Result<Option<SecretString>>;
    async fn delete(&self, key: &SecretKey) -> Result<()>;
    async fn contains(&self, key: &SecretKey) -> Result<bool> { ... }
    async fn healthcheck(&self) -> Result<()> { Ok(()) }
}

#[async_trait]
pub trait Notifier: Send + Sync {
    async fn notify(&self, subject: &str, body: &str) -> Result<()>;
}
```

### `SyncContext`

Owns `Arc<dyn BackupSink>`, `Arc<dyn SyncState>`, `Arc<dyn ProgressSink>`,
`CancellationToken`, `Account`, `repair_ids`. Ownership lets the context be moved
into `spawn_blocking` without lifetime issues.

## 3. Backup flow

1. `AppService::start_backup` selects the mailboxes, excludes already active
   ones, creates a `backup_runs` row and `run_accounts` rows, stores the
   `CancellationToken` in `active_runs`, and spawns a Tokio task.
2. `run_backup` limits concurrency with a `Semaphore` (1–4) and starts
   `run_backup_account`.
3. For each data kind:
   - the secret is missing → `kind_status = not_configured` (a dash in the UI);
   - the server is not configured → `kind_status = error`;
   - otherwise `ArchiveSink`, `DbSyncState`, and `SyncContext` are created;
   - `sink.begin()` → `source.sync(ctx)` → `sink.finish()`.
4. `ArchiveSink::put`:
   - validates the path (`safe_join`, rejects `..` and absolute paths);
   - writes to a temp file in the same directory while computing SHA-256 and
     size;
   - compares against the existing entry; unchanged → `Unchanged`;
   - for changed Yandex.Disk files, keeps the old version in
     `files/.versions/<sha>/<path>`, then applies retention;
   - calls `fsync` and atomically replaces the target file;
   - updates `archive_items` and `checksums` in SQLite;
   - deletes the old path and its checksum if the subject/UID changed the file
     name.
5. After a successful kind: `kind_status = ok` + `last_success_at`.
6. After a mailbox: a snapshot (`SnapshotService`), `checksums.sha256`, cleanup
   of deleted items per policy, and `run_accounts` is finalized.
7. After the run: the aggregated status (`success` / `partial` / `failed` /
   `cancelled`), the `backup://done` event, and an SMTP notification.

### Resumability

- IMAP: one cursor per folder, `{ uidvalidity, last_uid }`, updated after each
  folder/message is successfully written. When `UIDVALIDITY` changes, the folder
  is rescanned in full; `remote_id` includes the generation, so old messages are
  not overwritten.
- CalDAV/CardDAV: an ETag per object; unchanged objects are not downloaded.
- WebDAV: ETag (or Last-Modified) plus size; the tree is always walked in full,
  but GET is issued only for changed items.
- Yandex.Disk REST: `md5`/`modified` plus pagination.
- A failure on any item leaves already written items and cursors intact; the next
  run continues. The sink deduplicates by SHA-256, so re-downloading is safe.

### Graceful stop

The source checks `CancellationToken` between folders/items; the sink completes
the current atomic write. `sink.finish()` writes a partial
`checksums-<kind>.sha256`; the status is `cancelled`.

## 4. Restore

- `ArchiveStore` reads either the current index (`archive_items`) or the
  `manifest.json` of the selected snapshot.
- A `RestoreTarget` is created for each kind:
  - `ImapRestoreTarget` — APPEND to a folder, deduplication by `Message-ID`,
    flag restoration; reuses a single IMAP connection;
  - `WebDavRestoreTarget` — MKCOL on parents, HEAD before PUT;
  - `DavRestoreTarget` — find/create the calendar or address book, HEAD before
    PUT, UID from ICS/VCF.
- `restore_jobs` + `restore_items` track progress per item. A repeated run finds
  the unfinished job with the same source/snapshot/target and continues it,
  skipping `done`/`skipped`.
- Server data is neither deleted nor overwritten: if the object exists,
  `SkippedExists` is returned.

## 5. Integrity verification

- `VerifyService` re-reads every file (except `files/` unless enabled), computes
  SHA-256, and compares it against `checksums`.
- Results go to `verify_runs` and `verify_findings`; the item status is updated
  to `present` / `corrupt` / `missing`.
- "Download again" moves corrupt/missing items to `missing`; `needs_repair`
  returns them to their source on the next backup (IMAP UID, DAV href, WebDAV
  path).

## 6. Scheduling and background tasks

- In the app: a Tokio loop every 20 seconds compares `next_run` with the current
  time; when due, it calls `start_backup` with the `schedule` trigger.
- Without a GUI: `mailbackup-cli schedule install` creates:
  - Windows: `schtasks` (Task Scheduler), optionally `/RU SYSTEM`;
  - macOS: a LaunchAgent in `~/Library/LaunchAgents`;
  - Linux: a systemd user service + timer, optionally
    `loginctl enable-linger`.
- The "logged out" mode requires administrator/root; on failure it returns a
  clear error instead of a silent fallback.

## 7. Secrets

- `SecretKey { account_id, kind }`, where kind is
  mail/files/contacts/calendar/smtp.
- Windows/macOS: `keyring` (Credential Manager / Keychain), a healthcheck at
  startup, and a file fallback.
- Linux/headless: `EncryptedFileStore` — XChaCha20-Poly1305, master key in
  `master.key` (`0600`), vault `secrets.enc`, atomic replacement.
- `SecretString` zeroes memory on drop and prints as `***`.
- SQLite stores only `secret_refs` (that a secret exists and which backend
  holds it).

## 8. Tauri layer

- `src-tauri/src/commands.rs` — `#[tauri::command]` wrappers over `AppService`.
- `src-tauri/src/events.rs` — subscribes to `EventBus` and re-emits:
  `backup://progress`, `backup://error`, `backup://done`,
  `restore://progress`, `restore://done`,
  `verify://progress`, `verify://done`, `schedule://triggered`, `app://log`.
- `DesktopState { service: Arc<AppService> }`.
- Archive browser: SQLite FTS5 (`archive_fts`) plus metadata in `archive_items`;
  search and listing are served by the `archive_*` commands, and the message body
  is parsed by `mail-parser` only when opened, so the index does not duplicate
  the `.eml`.
- Deduplication: content with the same SHA-256 is stored in
  `<account>/_meta/objects/<sha>` and hardlinked into the regular archive path;
  if a hardlink is not possible, a copy is used.
- System tray: window close is intercepted (`CloseRequested` → `hide`), the tray
  menu contains "Open", "Back up all", "Open archive folder", and "Quit"; the
  `TrayIcon` is kept for the whole process lifetime.
- Plugins: `single-instance` (first), `notification`, `autostart`, `store`,
  `updater`, `opener`.
- `capabilities/default.json` restricts the permissions of the `main` window.

## 9. Error handling

- `CoreError` with the Config/InvalidInput/NotFound/Cancelled/Protocol/Storage/
  Secret/Io/Database/Internal variants.
- Clear hints for IMAP/HTTP 401: "The server rejected the login or password…",
  stating that an app password is required and IMAP must be enabled.
- A failure of one data kind does not interrupt the others:
  `run_accounts.status = partial`, details in `kind_status.last_error`, and the
  UI shows them on click.
- Interrupted runs are marked `failed` at startup (`recover_interrupted_runs`),
  but records and cursors are preserved.

## 10. Performance and reliability

- SQLite WAL, `busy_timeout=30s`, `foreign_keys=ON`.
- All files are written as temp + `fsync` + rename; on Windows the existing file
  is deleted immediately before the rename (the window is minimal and the data is
  recoverable).
- Message/file bodies are streamed (`ByteStream`) rather than fully buffered,
  except for a single IMAP batch.
- The IMAP client is synchronous (`imap` crate) and runs in `spawn_blocking`; it
  talks to the async part through a bounded `mpsc` channel (backpressure).
- HTTP uses `reqwest` + rustls.
- Mailbox concurrency is limited by a semaphore; within a mailbox, kinds are
  processed sequentially to avoid overloading the server and the disk.
