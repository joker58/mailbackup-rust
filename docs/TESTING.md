# Test Plan

## 1. Unit tests

| Area | File | What is checked |
|---|---|---|
| Names/paths | `crates/mailbackup-core/src/slug.rs` | Unicode, Windows-forbidden characters, `..`, reserved names, message name stability |
| Scheduling | `crates/mailbackup-core/src/schedule.rs` | daily/weekly/monthly/every N hours, day boundaries, end of month, DST |
| Policies | `crates/mailbackup-core/src/policy.rs` | "never delete" by default, grace period, versions/snapshots |
| Secrets | `crates/mailbackup-core/src/secret.rs`, `crates/mailbackup-crypto` | redacted Debug, keyring/vault, encryption, tamper detection |
| CSV | `crates/mailbackup-runtime/src/csv.rs` | `;`/TAB, quotes, empty fields, header, e-mail errors |
| ICS/VCF | `crates/mailbackup-protocols/src/parsers.rs` | UID, folded lines, validation |
| DAV XML | `crates/mailbackup-protocols/src/dav.rs` | multistatus, resourcetype, principal/home-set, etag, size, date |
| SQLite | `crates/mailbackup-storage/src/*.rs` | migrations, CRUD, kind_status, mark_missing, versions |
| Runtime | `crates/mailbackup-runtime/tests/service_smoke.rs` | global SMTP secret, starting a backup without passwords, `not_configured` statuses |

```bash
cargo test -p mailbackup-core -p mailbackup-crypto -p mailbackup-storage \
           -p mailbackup-protocols -p mailbackup-runtime
```

## 2. Integration HTTP tests (`wiremock`)

`crates/mailbackup-protocols/tests/http_sources.rs`:

- **WebDAV**: PROPFIND of a tree → recursive walk → file GET → stream into a fake
  `BackupSink`; the `files/...` path, the content, and the revision are checked.
- **CalDAV**: discovery (`current-user-principal` → `calendar-home-set` →
  collection) → REPORT → ICS GET; UID, path, ETag, and calendar name are checked.

```bash
cargo test -p mailbackup-protocols --test http_sources
```

The same approach applies to CardDAV (`addressbook-query`) and Yandex.Disk REST
(`wiremock` + JSON fixtures); the ICS/VCF and XML parsers are already covered by
unit tests.

## 3. E2E: archive → snapshot → verification → restore

`crates/mailbackup-storage/tests/e2e_archive.rs`:

1. `ArchiveSink::put` writes an `.eml` into a plain archive.
2. `write_account_checksums` creates `checksums.sha256`.
3. `SnapshotService::create` writes `manifest.json`.
4. `VerifyService::run` confirms the SHA-256.
5. `ArchiveStore` reads the item from the current state and from the snapshot.
6. The file on disk is corrupted → verification finds `corrupt`.
7. `mark_for_redownload` marks the item; `needs_repair` returns the remote_id to
   the source.

```bash
cargo test -p mailbackup-storage --test e2e_archive
```

The full UI scenario "backup → verification → restore" is performed manually on a
test mailbox (see below), because it requires real servers.

## 4. Live IMAP smoke test (optional)

```bash
export MAILBACKUP_TEST_EMAIL=...
export MAILBACKUP_TEST_MAIL_PASSWORD=...   # app password
export MAILBACKUP_TEST_IMAP_HOST=imap.mail.ru
cargo test -p mailbackup-protocols --test live_imap -- --ignored --nocapture
```

The test only logs in and sends `NOOP`/`LOGOUT`; it does not download mail. It is
not run in CI. Do not commit passwords; revoke the test password after checking.

## 5. Manual checklist

- [ ] Add a mailbox and leave only the mail password → three dashes in the
      dashboard and a green dot for mail.
- [ ] Wrong password → red dot, error text with a hint about the app password.
- [ ] "Back up all" → progress per mailbox/kind, "Stop" → cancelled status, the
      archive is readable.
- [ ] Add a second mailbox during a backup → the run does not wait for the first.
- [ ] Import a CSV with `;` and TAB → a password warning, the mailboxes appear.
- [ ] Export the template → the file with a BOM opens in Excel.
- [ ] Schedule daily/weekly/monthly/hours → the next run is displayed.
- [ ] Install a system task (without "logged out") → the task is visible in the
      scheduler; removal works.
- [ ] The SMTP password is saved; a test notification goes out.
- [ ] History: run → details per mailbox, errors are visible.
- [ ] Archive verification: a corrupted `.eml` → corrupt, "Download again" → the
      next backup re-downloads it.
- [ ] Restore into the same mailbox: messages are not duplicated (Message-ID),
      contacts/events are not overwritten.
- [ ] Restore from a snapshot by date.
- [ ] Batch restore from CSV.
- [ ] Dark/light/system theme, ru/en, the choice survives a restart.
- [ ] Single instance: a second launch focuses the window.
- [ ] Autostart can be enabled/disabled.

## 6. CI

`.github/workflows/ci.yml`:

- `frontend`: Node 22, `npm ci` (root + ui), `npm run ui:check`, `npm run ui:build`.
- `rust`: Ubuntu + WebKitGTK deps, `cargo fmt --check`, `cargo clippy`,
  `cargo test` per crate (without building Tauri).
- `build`: Windows/Ubuntu matrix, `npm run tauri build`, artifacts.

`.github/workflows/release.yml`: on a `v*` tag, builds signed updater artifacts
via `tauri-action` and publishes a GitHub Release.

## 7. Not covered automatically

- A real IMAP server with thousands of messages (load/timeouts).
- Real CalDAV/CardDAV servers with non-standard XML (Yandex, Mail.ru).
- Behavior on power loss during a rename (emulated only by atomic-write unit
  tests).
- Windows/Linux code signing and packaging checks.
