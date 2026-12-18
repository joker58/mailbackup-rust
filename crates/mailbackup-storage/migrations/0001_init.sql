-- MailBackup-Rust metadata schema.
--
-- The archive itself is plain files; this database is an index that makes
-- incremental backups, resume, snapshots and verification fast. It is stored
-- in the application data directory (not inside the archive) and is fully
-- rebuildable from the archive + manifests.
--
-- Timestamps are RFC3339 UTC strings for readability and portability.

PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS accounts (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    email           TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name    TEXT,
    provider        TEXT NOT NULL DEFAULT 'generic',
    enabled         INTEGER NOT NULL DEFAULT 1,
    imap_host       TEXT NOT NULL DEFAULT '',
    imap_port       INTEGER NOT NULL DEFAULT 993,
    imap_security   TEXT NOT NULL DEFAULT 'implicit',
    imap_username   TEXT,
    imap_auth       TEXT NOT NULL DEFAULT 'password',
    webdav_url      TEXT NOT NULL DEFAULT '',
    webdav_username TEXT,
    files_mode      TEXT NOT NULL DEFAULT 'webdav',
    caldav_url      TEXT NOT NULL DEFAULT '',
    carddav_url     TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

-- Only the *presence* of a secret is recorded here; the secret itself lives in
-- the OS keychain or in the encrypted vault file.
CREATE TABLE IF NOT EXISTS secret_refs (
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    backend     TEXT NOT NULL,
    reference   TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (account_id, kind)
);

CREATE TABLE IF NOT EXISTS backup_runs (
    id              TEXT PRIMARY KEY,
    trigger         TEXT NOT NULL,
    status          TEXT NOT NULL,
    started_at      TEXT NOT NULL,
    finished_at     TEXT,
    accounts_total  INTEGER NOT NULL DEFAULT 0,
    accounts_done   INTEGER NOT NULL DEFAULT 0,
    accounts_failed INTEGER NOT NULL DEFAULT 0,
    error           TEXT,
    stats_json      TEXT
);
CREATE INDEX IF NOT EXISTS idx_backup_runs_started ON backup_runs(started_at DESC);

CREATE TABLE IF NOT EXISTS run_accounts (
    run_id      TEXT NOT NULL REFERENCES backup_runs(id) ON DELETE CASCADE,
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    email       TEXT NOT NULL,
    status      TEXT NOT NULL,
    started_at  TEXT,
    finished_at TEXT,
    error       TEXT,
    stats_json  TEXT,
    PRIMARY KEY (run_id, account_id)
);
CREATE INDEX IF NOT EXISTS idx_run_accounts_account ON run_accounts(account_id);

-- Per-kind dashboard state: green / red / dash. Updated after every kind sync.
CREATE TABLE IF NOT EXISTS kind_status (
    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind            TEXT NOT NULL,
    state           TEXT NOT NULL,
    last_error      TEXT,
    last_success_at TEXT,
    last_run_id     TEXT,
    updated_at      TEXT NOT NULL,
    PRIMARY KEY (account_id, kind)
);

CREATE TABLE IF NOT EXISTS sync_state (
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    scope       TEXT NOT NULL,
    cursor_json TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (account_id, kind, scope)
);

CREATE TABLE IF NOT EXISTS archive_items (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL,
    remote_id     TEXT NOT NULL,
    scope         TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    sha256        TEXT NOT NULL,
    size_bytes    INTEGER NOT NULL,
    revision      TEXT,
    meta_json     TEXT NOT NULL DEFAULT '{}',
    status        TEXT NOT NULL DEFAULT 'present',
    first_seen_at TEXT NOT NULL,
    last_seen_at  TEXT NOT NULL,
    deleted_at    TEXT,
    verified_at   TEXT,
    UNIQUE (account_id, kind, remote_id)
);
CREATE INDEX IF NOT EXISTS idx_items_account_kind ON archive_items(account_id, kind, status);
CREATE INDEX IF NOT EXISTS idx_items_path ON archive_items(account_id, relative_path);

-- Previous versions of changed Disk files. The current version always lives at
-- `<account>/files/<path>`; history lives under `files/.versions/<sha>/<path>`.
CREATE TABLE IF NOT EXISTS item_versions (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id       INTEGER NOT NULL REFERENCES archive_items(id) ON DELETE CASCADE,
    sha256        TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    size_bytes    INTEGER NOT NULL,
    captured_at   TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_versions_item ON item_versions(item_id);

-- Denormalized checksum index used by "Проверка архива" and by the portable
-- checksums.sha256 files.
CREATE TABLE IF NOT EXISTS checksums (
    account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    sha256        TEXT NOT NULL,
    size_bytes    INTEGER NOT NULL,
    created_at    TEXT NOT NULL,
    verified_at   TEXT,
    PRIMARY KEY (account_id, kind, relative_path)
);

CREATE TABLE IF NOT EXISTS snapshots (
    id            TEXT PRIMARY KEY,
    account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    run_id        TEXT,
    created_at    TEXT NOT NULL,
    manifest_path TEXT NOT NULL,
    items_count   INTEGER NOT NULL,
    total_bytes   INTEGER NOT NULL,
    status        TEXT NOT NULL DEFAULT 'complete'
);
CREATE INDEX IF NOT EXISTS idx_snapshots_account ON snapshots(account_id, created_at DESC);

CREATE TABLE IF NOT EXISTS settings (
    key        TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS restore_jobs (
    id                TEXT PRIMARY KEY,
    source_account_id INTEGER NOT NULL,
    snapshot_id       TEXT,
    target_email      TEXT NOT NULL,
    target_json       TEXT NOT NULL,
    status            TEXT NOT NULL,
    started_at        TEXT NOT NULL,
    finished_at       TEXT,
    error             TEXT,
    total_items       INTEGER NOT NULL DEFAULT 0,
    done_items        INTEGER NOT NULL DEFAULT 0,
    failed_items      INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS restore_items (
    job_id    TEXT NOT NULL REFERENCES restore_jobs(id) ON DELETE CASCADE,
    account_id INTEGER NOT NULL,
    kind      TEXT NOT NULL,
    remote_id TEXT NOT NULL,
    status    TEXT NOT NULL,
    error     TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (job_id, kind, remote_id)
);

CREATE TABLE IF NOT EXISTS verify_runs (
    id            TEXT PRIMARY KEY,
    started_at    TEXT NOT NULL,
    finished_at   TEXT,
    include_files INTEGER NOT NULL DEFAULT 0,
    status        TEXT NOT NULL,
    checked       INTEGER NOT NULL DEFAULT 0,
    ok            INTEGER NOT NULL DEFAULT 0,
    corrupt       INTEGER NOT NULL DEFAULT 0,
    missing       INTEGER NOT NULL DEFAULT 0,
    skipped       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS verify_findings (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    verify_run_id   TEXT NOT NULL REFERENCES verify_runs(id) ON DELETE CASCADE,
    account_id      INTEGER NOT NULL,
    kind            TEXT NOT NULL,
    relative_path   TEXT NOT NULL,
    expected_sha256 TEXT NOT NULL,
    actual_sha256   TEXT,
    status          TEXT NOT NULL,
    message         TEXT
);
CREATE INDEX IF NOT EXISTS idx_findings_run ON verify_findings(verify_run_id);

CREATE TABLE IF NOT EXISTS schedules (
    id          TEXT PRIMARY KEY,
    spec_json   TEXT NOT NULL,
    enabled     INTEGER NOT NULL DEFAULT 1,
    last_run_at TEXT,
    next_run_at TEXT
);

CREATE TABLE IF NOT EXISTS schema_info (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
INSERT OR IGNORE INTO schema_info(key, value) VALUES ('version', '1');
