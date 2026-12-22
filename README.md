# MailBackup-Rust — own your IMAP email archive

**Back up Gmail, Outlook/Microsoft 365, Mail.ru, Yandex 360 and any IMAP,
WebDAV, CalDAV or CardDAV account into plain files you control.**

MailBackup-Rust is a cross-platform desktop application for **automated email
backup**, **IMAP archiving**, **contact and calendar backup**, and **WebDAV file
backup**. Providers can lose mail, close accounts or change their terms; a
backup on your own disk is the copy that is really yours.

The result is an open, future-proof archive that can be read without the app:
`.eml` messages, `.vcf` contacts, `.ics` calendar events, original files,
`checksums.sha256`, a JSONL journal and JSON snapshot manifests. Incremental
backups are resumable, deduplicated, optionally compressed and encrypted, and
can be mirrored to S3-compatible storage.

[GitHub repository](https://github.com/joker58/mailbackup-rust) ·
[Download releases](https://github.com/joker58/mailbackup-rust/releases) ·
[MIT License](LICENSE)

## Screenshots

English-interface screenshots of every main screen (and all Settings tabs) are
available locally in [docs/screenshots](docs/screenshots/). Email addresses,
message subjects, senders and recipients are blurred on the screenshots.

| Screen | Preview |
| --- | --- |
| Dashboard | ![Dashboard](docs/screenshots/dashboard.png) |
| Accounts | ![Accounts](docs/screenshots/accounts.png) |
| Archive | ![Archive](docs/screenshots/archive.png) |
| Run history | ![Run history](docs/screenshots/history.png) |
| Restore | ![Restore](docs/screenshots/restore.png) |
| Verify archive | ![Verify archive](docs/screenshots/verify.png) |
| Settings — General | ![Settings General](docs/screenshots/settings-general.png) |
| Settings — Schedule | ![Settings Schedule](docs/screenshots/settings-schedule.png) |
| Settings — Windows service | ![Settings Windows service](docs/screenshots/settings-service.png) |
| Settings — Mail & notifications | ![Settings Mail and notifications](docs/screenshots/settings-mail-notifications.png) |
| Settings — Storage | ![Settings Storage](docs/screenshots/settings-storage.png) |
| Settings — IMAP directory | ![Settings IMAP directory](docs/screenshots/settings-imap-directory.png) |
| Settings — About | ![Settings About](docs/screenshots/settings-about.png) |

Open [docs/screenshots/index.html](docs/screenshots/index.html) in a browser
for a local gallery view.

## Why MailBackup-Rust?

- **Everything is a file.** No vendor lock-in and no proprietary database:
  every message is a standard `.eml`, every contact a `.vcf`, every event an
  `.ics`. Any mail client or text editor can open the archive.
- **Read-only by design.** Message bodies are fetched with `BODY.PEEK[]`, so a
  backup never marks messages as read. Server-side deletion only happens when
  the retention policy explicitly asks for it.
- **One workflow, many providers.** Gmail, Outlook/Microsoft 365, Mail.ru,
  Yandex 360, Yahoo, iCloud, German, Portuguese and Spanish providers, plus
  custom IMAP/DAV servers.
- **Reliable incremental backup.** IMAP `UIDVALIDITY`/`UID` cursors, DAV ETags
  and WebDAV hashes survive restarts and network interruptions.
- **Recoverable, not just downloadable.** SHA-256 checksums, point-in-time
  snapshots, integrity verification, re-download of damaged items, selective
  restore and legal hold.
- **Private by default.** Passwords live in the OS keychain or an encrypted
  vault, never in the archive database or logs. Optional archive encryption and
  an application lock protect the rest.
- **Portable desktop app.** Rust + Tauri, native Windows and Linux builds,
  tray mode, autostart and system scheduler integration.

## Features

### Email and IMAP backup

- Gmail, Outlook/Microsoft 365, Mail.ru, Yandex 360, Yahoo, iCloud, Zoho, GMX,
  WEB.DE, T-Online, Freenet, Posteo, mailbox.org, 1&1/IONOS, SAPO,
  Clix/mail.pt, NOS Netcabo, Terra, Movistar, Orange España and Generic IMAP.
- Read-only `BODY.PEEK[]` message access: no `\Seen` changes from a backup.
- Folder discovery, modified UTF-7 folder names, flags, internal dates and
  message bodies.
- Search and export to EML, MBOX, VCF and ICS.
- Text preview with attachments; HTML-only messages can be downloaded as EML
  and opened in a regular mail client.

### Contacts, calendar and files

- CardDAV contacts and CalDAV calendars with standards-based discovery
  (`/.well-known/caldav`, `/.well-known/carddav`).
- WebDAV file backup, including Yandex Disk REST mode.
- Gmail IMAP with OAuth 2.0 (XOAUTH2), PKCE and automatic access-token
  refresh; a built-in MailBackup-Rust Desktop OAuth client means no Google
  Cloud setup is normally required. See [docs/OAUTH_GMAIL.md](docs/OAUTH_GMAIL.md).
- Contacts and calendar snapshots, restore and integrity checks.

### Archive and recovery

- Open archive format with SHA-256 checksums and a JSONL journal; the index can
  be rebuilt from the files.
- Deduplication, optional gzip compression and XChaCha20-Poly1305 encryption.
- S3-compatible mirror; the local archive remains a working cache.
- Point-in-time snapshots and legal hold.
- Selective restore from the archive UI or batch CSV.
- Archive verification with re-download of missing or damaged items.

### Security and operations

- Passwords are stored in the OS keychain or an encrypted vault, never in the
  archive database or logs.
- Optional application password with startup and idle-time locking.
- Scheduled backups with Windows Task Scheduler, systemd user timer, or an
  in-process scheduler.
- **Windows server mode:** headless `mailbackup-service.exe` runs under a
  dedicated account, independently of a logged-in desktop session.
- SMTP notifications for successful or failed runs.
- Native “Save as…” dialog for templates, messages and attachments, remembering
  the last folder.
- Five UI languages: English, Russian, Portuguese, Spanish and German.

## Supported providers

| Region | Providers |
|---|---|
| Global | Gmail, Outlook/Microsoft 365, Yahoo, iCloud, Zoho |
| Germany | GMX, WEB.DE, T-Online, Freenet, Posteo, mailbox.org, 1&1/IONOS |
| Portugal | SAPO, Clix/mail.pt, NOS Netcabo |
| Spain | Terra, Movistar, Orange España |
| Russia | Yandex 360, Mail.ru |
| Custom | Any IMAP / WebDAV / CalDAV / CardDAV server |

The built-in **IMAP directory** is available in the account form and in
**Settings → IMAP directory**. Selecting a provider fills in the IMAP host,
port and encryption. Gmail accounts can sign in with OAuth 2.0 (no app password
needed): the app uses its built-in MailBackup-Rust OAuth client, so normally
you just click **Sign in with Google** in the account form. A custom OAuth
client remains available under **Settings → Mail & notifications → Custom OAuth
client (advanced)** for migration or separate Google Cloud projects. While the
developer project is in Google Testing status, only its Test users can sign in
and refresh tokens are limited to about seven days; public distribution
requires Google restricted-scope verification. Outlook/Microsoft 365 may still
require an app password or a tenant-approved OAuth setup.

## Languages

The UI is available in:

- English
- Russian
- Portuguese
- Spanish
- German

On first launch the app detects the operating-system language and falls back to
English when the language is not supported. The language can be changed in
Settings or from the top bar.

## Installation

Download the latest installer from
[GitHub Releases](https://github.com/joker58/mailbackup-rust/releases):

- Windows: `.msi` or `-setup.exe`
- Linux: `.deb`, `.rpm`, `.AppImage`

The bundled `mailbackup-cli` lives next to the GUI, so system tasks do not need
a separate CLI installation or `PATH` changes.

## Build from source

Requirements: Rust stable, Node.js 22 and npm.

```bash
npm ci
npm --prefix ui ci
npm run ui:check
cargo test --workspace
npm run build
```

Installers are written to `target/release/bundle/`.

CLI:

```bash
cargo build -p mailbackup-cli --release
```

## Usage

1. Add an account and choose a provider (or enter a custom IMAP host).
2. Enable the data types you need: Mail, Files, Contacts, Calendar.
3. Enter app passwords for those types.
4. Run a backup or configure a schedule.
5. Browse, search, export or restore from the Archive screen.

## Auto-updates

The app checks GitHub Releases. When a signed `latest.json` updater manifest is
published, the updater plugin uses it; otherwise the app falls back to the
GitHub Releases API and reports the latest available version with a download
link instead of failing.

## Documentation

- [Как добавить учетную запись Gmail](docs/ADD_GMAIL_ACCOUNT.md) (in Russian)
- [Gmail OAuth 2.0 (IMAP)](docs/OAUTH_GMAIL.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Archive format](docs/ARCHIVE_FORMAT.md)
- [Database](docs/DATABASE.md)
- [Testing](docs/TESTING.md)
- [Windows server mode](docs/SERVER_MODE.md)
- [Brand assets and logo sources](branding/README.md)

## License

MIT. See [LICENSE](LICENSE).

## Keywords

IMAP backup, email backup, Gmail backup, Outlook backup, Mail.ru backup,
Yandex backup, CalDAV backup, CardDAV backup, WebDAV backup, email archiver,
open-source email backup, Rust, Tauri, cross-platform backup, S3 archive.
