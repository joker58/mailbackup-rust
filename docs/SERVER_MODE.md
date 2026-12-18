# Windows Server Mode

Run MailBackup-Rust without an interactive user session by installing
`mailbackup-service.exe` as a Windows service under a **dedicated account**.

The service reads the existing SQLite settings, runs the same `AppService` as
the GUI, and starts a scheduled backup whenever `settings.schedule` is due.

## Requirements

- Windows x64.
- **Recommended:** the Windows virtual service account
  `NT SERVICE\MailBackupService` (created by the GUI; no password).
- Alternatively, a dedicated local or domain account with **Log on as a
  service** (`SeServiceLogonRight`).
- Data directory readable/writable by the service account.
- Archive directory readable/writable by the service account.
- Secret backend must be **Encrypted file**, not the interactive Windows
  Credential Manager. The encrypted vault key is a file inside the data
  directory, so it can be read by the service account after ACL grant.
- Gmail OAuth 2.0 accounts must be authorized once in the GUI using the same
  data directory. The service then refreshes access tokens from the stored
  refresh token and client secret; see [OAUTH_GMAIL.md](OAUTH_GMAIL.md).

Do not use `LocalSystem`: it has a separate profile and cannot read the user's
data directory or Credential Manager.

### Virtual service account

The GUI defaults to the virtual account:

```text
NT SERVICE\MailBackupService
```

It has no password, cannot log on interactively, and is removed together with
the service. The GUI creates the service, switches it to the VSA and only then
grants ACLs (the VSA SID does not exist before the service is registered).

The virtual account does **not** have a user profile or Credential Manager.
Use `C:\ProgramData`-style directories and `Encrypted file` secrets, or grant
ACLs to the VSA SID on the existing data/archive directories.


## 1. Prepare the account

Create the account and grant the service logon right:

```powershell
net user MailBackupSvc "StrongPassword" /add /passwordchg:no
# Local Security Policy -> Local Policies -> User Rights Assignment
# -> Log on as a service -> add MailBackupSvc
```

A dedicated account is better than a normal user account: its password can be
long-lived, it has no interactive desktop, and it can be granted access only to
the MailBackup data and archive directories.

## 2. Prepare data

The service account must see the same SQLite database, settings and encrypted
vault as the backup configuration.

Option A: use the existing per-user data directory and grant ACLs to the
service account. This keeps the existing archive path from the database.

Option B: seed a server data directory:

```powershell
.\scripts\install-mailbackup-service.ps1 `
  -Account '.\MailBackupSvc' `
  -Password 'StrongPassword' `
  -DataDir 'C:\ProgramData\MailBackup-Rust' `
  -ArchiveDir 'C:\ProgramData\MailBackup-Archive' `
  -SeedFrom "$env:LOCALAPPDATA\MailBackup-Rust"
```

Before seeding, close the GUI. If the current secret backend is the Windows
Credential Manager, switch it to **Encrypted file** and re-save the account
passwords before copying: the service account cannot read the interactive
user's Credential Manager.

The archive path is stored in the database. If you move the archive, change it
in the GUI before seeding and then run the service installer with the same
`-ArchiveDir`.

## 3. Install from the GUI

The easiest path is **Settings → Windows service (server mode)**:

1. Start MailBackup-Rust **as administrator** (the service commands use SCM and
   `icacls`).
2. Enter the dedicated account (for example `.\MailBackupSvc`) and its password.
3. Confirm the data directory and the archive directory.
4. Click **Install service**.
5. Use **Start / Stop / Restart** and **Uninstall service** in the same card.

The GUI grants ACLs to the two directories, creates `MailBackupService`, sets
automatic start and restart-on-failure, and starts the service. The password is
passed to Windows SCM and is not stored by the GUI.

Use the script below instead when the data directory must be seeded or the
account has to be prepared interactively.

## 4. Install with the PowerShell script

Build the service binary, then run the installer from an elevated PowerShell:

```powershell
cargo build -p mailbackup-cli --release --bin mailbackup-service

.\scripts\install-mailbackup-service.ps1 `
  -Account '.\MailBackupSvc' `
  -Password 'StrongPassword' `
  -DataDir 'C:\ProgramData\MailBackup-Rust' `
  -ArchiveDir 'C:\ProgramData\MailBackup-Archive'
```

The script:

1. Creates the data/archive directories.
2. Optionally copies the seed data.
3. Grants the service account full control with `icacls`.
4. Creates `MailBackupService` with `sc.exe` and the account credentials.
5. Configures restart-on-failure and starts the service.

The password is passed to `sc.exe` once and stored by Windows Service Control
Manager, not by MailBackup-Rust.

## 5. Verify

```powershell
sc.exe query MailBackupService
Get-Content 'C:\ProgramData\MailBackup-Rust\logs\mailbackup.log' -Tail 50
```

Check that:

- service state is `RUNNING`;
- the log contains `MailBackup service started`;
- the schedule is enabled in the copied settings;
- a test schedule has produced a run.

## 6. Remove

```powershell
.\scripts\uninstall-mailbackup-service.ps1
```

Data, archive and the service account are left untouched.

## Limitations

- The service has no GUI; manage accounts and schedule with the desktop app or
  CLI against the same data directory.
- The service and GUI should not run backups against the same SQLite database
  at the same time. Stop the service before maintenance, then start it again.
- A changed service-account password must be updated with
  `sc.exe config MailBackupService password= ...`.
- The archive path must be accessible to the service account. Grant ACLs after
  moving an archive.
- The default secret backend is now `Encrypted file`. Existing installations
  with `Auto` or `OS keyring` must switch to `Encrypted file` and re-save the
  account passwords before running the service under a dedicated account.
