# Archive Format

The archive is plain files. The application is not required to read messages,
contacts, events, or files.

## Tree

```
<archive_root>/
├── _meta/
│   └── snapshots/
│       └── 2026-12-05_183000_ab12cd34/
│           └── user@yandex.ru/
│               └── manifest.json
└── user@yandex.ru/
    ├── mail/
    │   ├── INBOX/
    │   │   ├── 1_Hello.eml
    │   │   └── 2_Отчёт.eml
    │   └── Отправленные/
    │       └── 42_Re_привет.eml
    ├── files/
    │   ├── Documents/
    │   │   └── report.pdf
    │   └── .versions/
    │       └── <sha256>/
    │           └── Documents/report.pdf
    ├── contacts/
    │   └── contact-uid.vcf
    ├── calendar/
    │   └── Основной/
    │       └── event-uid.ics
    ├── checksums.sha256
    └── _meta/
        ├── state.jsonl
        ├── checksums-mail.sha256
        ├── checksums-files.sha256
        ├── checksums-contacts.sha256
        ├── checksums-calendar.sha256
        └── snapshots/
            └── 2026-12-05_183000_ab12cd34/
                └── manifest.json
```

## Naming rules

- `<account_email>` is the lowercased e-mail; characters not allowed on Windows
  are replaced with `_`; reserved names (`CON`, `NUL`, …) get an `_` prefix.
- IMAP folders keep their hierarchy (`INBOX/Отчёты` → `mail/INBOX/Отчёты/`).
- Message file name: `<UID>_<subject_slug>.eml`. The subject goes through a
  Unicode-safe slug: spaces → `_`, forbidden characters are removed, the length
  is capped at 60 characters; an empty subject → `no_subject`.
- The `UID` in the name is the IMAP UID, while `remote_id` in the DB additionally
  contains `#<UIDVALIDITY>`, so a generation change does not overwrite old
  messages.
- Contacts: `contacts/<UID>.vcf`.
- Calendar: `calendar/<displayname>/<UID>.ics`.
- Files: `files/<path>` "as is"; unsafe segments are replaced and `..` is
  dropped; on a collision after normalization `__<hash>` is appended.
- Changed files: the current version is `files/<path>`, the old one is
  `files/.versions/<sha256>/<path>`.

## Checksums

`checksums.sha256` uses the GNU `sha256sum`-compatible format:

```
<64 hex>  mail/INBOX/1_Hello.eml
<64 hex>  contacts/contact-uid.vcf
```

Sorted by path; UTF-8; LF. The `_meta/checksums-<kind>.sha256` files are written
after each data kind, and the combined `checksums.sha256` after the mailbox
finishes.

Verification re-reads the files and compares SHA-256. `files/` is skipped by
default; it is enabled by a setting/flag.

## Snapshot (`manifest.json`)

```json
{
  "version": 1,
  "runId": "9f0f…",
  "accountId": 1,
  "accountEmail": "user@yandex.ru",
  "createdAt": "2026-12-05T15:30:00Z",
  "items": [
    {
      "kind": "mail",
      "remoteId": "INBOX/1#42",
      "scope": "INBOX",
      "relativePath": "mail/INBOX/1_Hello.eml",
      "sha256": "…",
      "sizeBytes": 1234,
      "meta": {
        "folder": "INBOX",
        "uid": 1,
        "uidValidity": 42,
        "flags": ["\\Seen"],
        "subject": "Hello",
        "messageId": "<hello@example.org>"
      }
    }
  ]
}
```

`meta` contains the IMAP flags/UID/Message-ID or the calendar/address book name
and content type — enough to restore without SQLite.

## `_meta/state.jsonl` journal

One JSON line per completed sync:

```json
{"ts":"…","event":"sync_finished","kind":"mail","items":1234,"checksums":"checksums-mail.sha256"}
```

## Storage modes

- `normal` — plain `.eml`/`.vcf`/`.ics`/files.
- `compress` — `.gz` is appended to the names; reading/restore/export decompress
  automatically.
- `encrypt` — the file gets `.enc` (XChaCha20-Poly1305, format `MBENC001` + nonce
  + ciphertext); the key is stored in the system keychain and is not in the
  archive.
- Combined — `.gz.enc` (gzip first, then encryption).
- Existing files are not re-encoded when the mode changes; the new mode applies
  to new/changed objects. Integrity verification hashes exactly the stored
  (compressed/encrypted) file.

## Retention policies

- The global `deletedRemoteDays` policy sets the retention period for objects
  deleted on the server.
- The `retention_rules` table sets a period for a specific mailbox, data kind,
  and/or folder. A more specific rule takes precedence; a rule with
  `deleted_remote_days = null` means "never delete".
- `legal_hold = 1` on an object blocks any deletion regardless of the rules.

- `deletedRemoteDays = null` (the default) — nothing is deleted; messages deleted
  on the server stay in the archive.
- `deletedRemoteDays = N` — items with the `deleted_remote` status older than N
  days are removed from the archive together with their checksum.
- `keepFileVersions` — how many old file versions to keep (0 — current only).
- `keepSnapshots` — how many snapshots per mailbox to keep; older manifests and
  directories are removed.

## Atomicity

- Temp file in the same directory → `fsync` → rename.
- Windows: if the target file exists, it is deleted immediately before the
  rename (minimal window; the file can be downloaded again).
- SQLite WAL: committing the index and the file is not a single transaction, so
  the sink writes the file first and updates the DB afterwards. If a failure
  occurs between the steps, the next run sees the mismatch and either
  overwrites or marks the item.
