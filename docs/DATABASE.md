# SQLite Schema

DDL: [`crates/mailbackup-storage/migrations/0001_init.sql`](../crates/mailbackup-storage/migrations/0001_init.sql).

The database is an index, not a source of truth: the archive can be read without
it, and snapshot manifests are self-contained. DB file:
`<data_dir>/mailbackup.db`, **WAL** mode, `foreign_keys=ON`, `busy_timeout=30s`.

## Tables

| Table | Purpose |
|---|---|
| `accounts` | Mailboxes: email (UNIQUE, NOCASE), provider, IMAP/WebDAV/CalDAV/CardDAV, enabled, timestamps |
| `secret_refs` | Only the fact that a secret exists: `(account_id, kind, backend)`. The secret itself is in the keyring/vault |
| `backup_runs` | A run: id (UUID), trigger, status, started/finished, counters, stats_json |
| `run_accounts` | Per-mailbox result within a run: status, stats_json, error |
| `kind_status` | Dashboard state: ok/error/never/running/not_configured/cancelled + last_error |
| `sync_state` | Cursors: `(account_id, kind, scope)` → JSON (IMAP UIDVALIDITY/UID, ETag) |
| `archive_items` | Archive index: remote_id, relative_path, SHA-256, size, revision, meta_json, status, subject/from/to/sent_at, has_attachments, legal_hold |
| `archive_fts` | FTS5 index: subject, from_addr, to_addr, body; `rowid = archive_items.id` |
| `item_versions` | History of changed Yandex.Disk files; version path |
| `checksums` | Denormalized SHA-256 by `(account_id, kind, relative_path)` |
| `snapshots` | Snapshots: manifest_path (relative to the archive), items_count, total_bytes |
| `retention_rules` | Rules per mailbox/kind/folder: `deleted_remote_days` (NULL = never), enabled |
| `settings` | Settings JSON (`key='app'`) |
| `restore_jobs` | Restore job: source, snapshot, target, status, counters |
| `restore_items` | Per-item progress: done/skipped/error; key `(job_id, kind, remote_id)` |
| `verify_runs` | Verification: checked/ok/corrupt/missing/skipped |
| `verify_findings` | Problem items from a verification with the expected/actual SHA-256 |
| `schedules` | Schedule specification for the CLI/scheduler |
| `schema_info` | Schema version |

## Invariants

- `accounts.email` is unique case-insensitively; the e-mail is the natural import
  key (`INSERT … ON CONFLICT` is not used, updates go through `save_account`).
- `archive_items UNIQUE(account_id, kind, remote_id)` — each remote object is
  stored once; a repeated `put` updates the record.
- `checksums PRIMARY KEY(account_id, kind, relative_path)`.
- `snapshots.manifest_path` is a relative path so the archive can be moved.
- `restore_items` and `sync_state` are deleted cascading with the mailbox.
- Deleting a mailbox (`accounts`) cascades to its metadata; archive files remain
  unless the user chose "delete archive".

## Typical queries

```sql
-- dashboard: state per kind
SELECT kind, state, last_error, last_success_at
FROM kind_status WHERE account_id = ?;

-- what to re-download after verification
SELECT remote_id FROM archive_items
WHERE account_id = ? AND kind = ? AND status IN ('corrupt', 'missing');

-- items of the current archive for a snapshot
SELECT * FROM archive_items
WHERE account_id = ? AND status = 'present'
ORDER BY kind, relative_path;

-- latest mailbox run
SELECT ra.* FROM run_accounts ra
JOIN backup_runs br ON br.id = ra.run_id
WHERE ra.account_id = ? ORDER BY br.started_at DESC LIMIT 1;
```

## Recovering the database

If `mailbackup.db` is lost:

1. The archive files and `checksums.sha256` remain readable.
2. Snapshots (`_meta/snapshots/*/manifest.json`) contain everything needed for
   restore: path, SHA-256, scope, meta (flags, UID, Message-ID).
3. Import the mailboxes again; the next backup rebuilds the index. Content that
   was already downloaded is not fetched again: the sink compares SHA-256/size.
4. To restore from a snapshot, use the manifest directly (CLI/script) or create a
   job with the snapshot id after importing the metadata manually.

## Why not `state.sqlite` inside the archive

The requirement allows either `state.sqlite` **or** a JSONL journal. The latter
was chosen: `<account>/_meta/state.jsonl` is a journal of completed syncs, while
the canonical DB lives in the application directory, so as to:
- avoid locking the archive for writing during reads/copies;
- keep user files and the service DB separate;
- reduce the risk of archive corruption on power loss.

At the same time, `checksums.sha256`, the JSON manifests, and the plain files make
the archive fully self-contained for reading and restore.
