# Feature comparison: MailBackup-Rust vs AmberChest

Reference: [sphings79/amberchest](https://github.com/sphings79/amberchest),
reviewed 2026-12-08.

## Where MailBackup-Rust is stronger

| Area | MailBackup-Rust | AmberChest |
|---|---|---|
| Contacts and calendars | CardDAV + CalDAV with discovery | IMAP mail only; DAV is explicitly not planned |
| Files | WebDAV and Yandex Disk REST | Not supported |
| Off-site copy | S3-compatible mirror | No S3 mirror |
| Archive protection | Snapshots, legal hold, retention rules | Protection date and per-account deletion policy |
| Encryption | Optional archive encryption + compressed `.gz` | Optional archive encryption |
| Password storage | OS keychain or encrypted vault | One encrypted `config.enc` |
| Providers | Provider presets for Gmail, Outlook, Mail.ru, Yandex, German/Portuguese/Spanish providers | Generic IMAP; Gmail/Microsoft via OAuth |
| UI languages | English, Russian, Portuguese, Spanish, German | English, German |
| Desktop platforms | Windows and Linux (macOS removed from builds) | Windows, macOS, Linux + Docker |

## Gaps in MailBackup-Rust

Priority: **P1** = blocks important real-world use; **P2** = valuable
differentiator; **P3** = polish.

| Missing feature | AmberChest implementation | Why it matters | Priority |
|---|---|---|---|
| OAuth 2.0 for Gmail and Microsoft 365 | Device code for Microsoft, browser flow for Gmail, automatic refresh | Google/Microsoft increasingly reject plain IMAP passwords | P1 |
| Docker/headless web UI | Same engine and UI in a container with cron | Backups run with the PC off; NAS/Home Assistant deployment | P1 |
| Per-account folder selection | Folder tree with checkboxes, remembered per account, special-use preselects | Avoid archiving Junk/Trash or huge unwanted folders | P1 |
| Attachment export | Four layouts, filters, content dedup, CSV/JSON manifest | Turns the archive into a usable document store | P1 |
| MCP / AI access | Search, read, export and optionally operate the app; permission groups | Lets assistants query the archive safely | P2 |
| Move detection between folders | Fingerprint before body fetch, local move instead of re-download | Avoids duplicate downloads for reorganised mailboxes | P2 |
| Compare folder counts with server | One `STATUS` per folder in Verify | Answers “is anything missing on the server?” | P2 |
| Full-text extraction from PDF/Office/ZIP/TAR | Indexes attachment contents | Finds documents, not only message text | P2 |
| Sandboxed HTML message viewer | Renders HTML in a sandbox with external content blocked | Reads newsletters safely inside the app | P2 |
| PDF export | One PDF per message | Archiving/printing without a mail client | P2 |
| Archive statistics | Per year, sender, folder, attachment type | Capacity planning and mailbox insight | P2 |
| Disk space guard | Warning threshold and stop threshold | Prevents a backup from filling the disk | P2 |
| Webhook notifications | ntfy, Gotify, Discord, Apprise | More useful than SMTP-only alerts | P2 |
| MQTT / Home Assistant | MQTT discovery, sensors and backup button | Home-lab automation and monitoring | P2 |
| Move archive to another instance | Files travel, index rebuilt from journals | Migration from desktop to NAS/container | P3 |
| `index.html` register per folder | Browsable archive without the app | Read-only hand-off and long-term access | P3 |
| PWA / phone access | Installable web interface | Check backups from a phone | P3 |
| Read-only web login and login rate limiting | Separate read-only password, lockout after wrong attempts | Safe remote access for several people | P3 |

## Existing parity

Both projects provide:

- incremental IMAP backup with UID/UIDVALIDITY cursors;
- plain `.eml` files readable without the application;
- `BODY.PEEK[]` message fetching without setting `\Seen`;
- restore by appending, with Message-ID de-duplication;
- archive checksum verification;
- scheduled backups (different mechanisms);
- optional archive encryption;
- local archive browsing and search;
- Windows and Linux desktop builds.
