# Gmail OAuth 2.0 (IMAP)

Пошаговая инструкция для пользователя: [Как добавить учетную запись Gmail в MailBackup-Rust](ADD_GMAIL_ACCOUNT.md).

MailBackup-Rust collects Gmail through OAuth 2.0 without an app password. The
desktop app uses Google's installed-app loopback flow with PKCE (S256) and
authenticates IMAP with SASL XOAUTH2. A short-lived access token is obtained
from the stored per-account refresh token before every mail run.

This currently covers **mail collection over IMAP**. OAuth for SMTP
notifications, Outlook/Microsoft 365 and Yandex is not included.

## Built-in developer OAuth client

Normal users do **not** need to create a Google Cloud project, enter a Client
ID or upload a JSON file. The application ships with one Google **Desktop app**
OAuth client created by the MailBackup-Rust developer:

- the release build embeds the Client ID and Desktop client secret at compile
  time; the credentials are **not stored in the public repository** (they are
  provided to the build through GitHub Actions secrets/variables or local
  environment variables);
- a Desktop client is a public OAuth client, so its client secret is a public
  client parameter, not a confidential server secret;
- each user still gets an individual refresh token stored only in that user's
  local secret vault;
- Google sign-in uses the system browser, a loopback redirect on
  `http://127.0.0.1:<random port>`, a random `state` value and PKCE.

To connect a Gmail account:

1. **Accounts → add or edit a Gmail account**.
2. Provider: **Gmail**, server `imap.gmail.com`, port `993`, SSL/TLS.
3. **IMAP authentication**: **OAuth 2.0 (Google)**.
4. Click **Войти через Google** (Sign in with Google). For a new account the
   normal **Save** button also starts the Google sign-in automatically.
5. Enable IMAP in Gmail: **Settings → Forwarding and POP/IMAP → Enable IMAP**.

For security, the client secret is never sent back to the UI. In the account
form only the refresh token is stored; it is never written to SQLite, archive
files, logs or the repository.

## Build-time configuration (GitHub Actions / local builds)

The built-in client is supplied at build time through:

```text
MAILBACKUP_GOOGLE_CLIENT_ID=...apps.googleusercontent.com
MAILBACKUP_GOOGLE_CLIENT_SECRET=...
```

For GitHub Actions, configure repository **Variables/Secrets** with these
names. The release workflow reads:

- `MAILBACKUP_GOOGLE_CLIENT_ID` from a repository variable (falling back to a
  secret);
- `MAILBACKUP_GOOGLE_CLIENT_SECRET` from a repository secret (falling back to
  a variable).

The release workflow fails before building if either value is missing, so a
release cannot accidentally ship without the built-in client. CI builds pick
up the same values when they are available to the workflow.

For a local build, set both variables in the shell before `npm run build` or
`cargo build`, for example in PowerShell:

```powershell
$env:MAILBACKUP_GOOGLE_CLIENT_ID = "...apps.googleusercontent.com"
$env:MAILBACKUP_GOOGLE_CLIENT_SECRET = "..."
npm run build
```

The runtime crate has a `build.rs` that tracks both variables, so Cargo
rebuilds the GUI, CLI and `mailbackup-service` binaries when they change.
Without these variables the application still compiles, but the built-in
client is unavailable and the UI directs the developer to the custom OAuth
client configuration below. Only a Desktop app client should be used; Web
Application clients are rejected by the JSON importer.

## Advanced per-install custom OAuth client

The previous per-install configuration remains available for migration and
separate Google Cloud projects. It is hidden under:

**Settings → Почта и уведомления → OAuth 2.0 (Gmail) → Свой OAuth-клиент
(дополнительно)**.

There you can enter a custom Client ID, save a Client Secret, or import the
downloaded `client_secret_*.json` file for a **Desktop app** client.

Resolution order:

1. an explicit per-install custom Client ID in settings (legacy/advanced);
2. the built-in developer client, or the compile-time developer override.

A custom refresh token is bound to the OAuth client that issued it. If you
reset a custom client back to the built-in client, existing Gmail accounts must
sign in through Google again. The reset button warns about this before clearing
the custom configuration. If an existing custom configuration is exactly
identical to the embedded client (same Client ID and Client Secret), the
application switches to the built-in client automatically; the refresh tokens
remain valid because the Client ID is unchanged.

## Google Cloud testing status and verification

The developer Google Cloud project is currently in **Testing** publishing
status. While it remains Testing:

- only Google accounts listed as Test users can complete sign-in;
- refresh tokens issued by that project are generally limited to about seven
  days;
- users see an unverified-app warning.

For distribution to arbitrary Google accounts, the developer must move the
project to Production and complete Google's restricted-scope verification for
`https://mail.google.com/`. A public site with a Privacy Policy and a
demonstration video will be needed. These are external Google Cloud tasks; see
[OAUTH_VERIFICATION.md](OAUTH_VERIFICATION.md) for the checklist.

## Server / Windows service mode

Sign in once in the GUI using the same data directory that the service uses.
`mailbackup-service.exe` is built with the same build-time OAuth client as the
GUI, reads the per-account refresh token from the secret vault and refreshes
access tokens headlessly.

For the virtual service account (`NT SERVICE\MailBackupService`) the secret
backend must be **Encrypted file** (the default), not Windows Credential
Manager. See [SERVER_MODE.md](SERVER_MODE.md).

If the refresh token is revoked, expires (Testing mode), or the Google account
password changes, the scheduled run reports an OAuth error. Open the account in
the GUI, click **Переподключить Google** (Reconnect Google) under the same data
directory, and restart the service if it uses a different data directory.

## Security notes

- The built-in Desktop client secret is public client configuration and is not
  a confidential server secret. It is injected at build time and is not stored
  in the public repository. No server-side application secrets are embedded.
- Refresh tokens are stored per account in the configured secret vault. Access
  tokens are kept in memory for the duration of a run/probe and sent only to
  `imap.gmail.com` in the XOAUTH2 SASL exchange.
- PKCE S256 is always used; the `code_verifier` is generated per attempt and
  never logged. The loopback listener binds to `127.0.0.1` on a random port and
  validates a random `state` value before exchanging the authorization code.
- Requested scopes: `openid email` (to verify the chosen Google account) and
  `https://mail.google.com/` (Gmail IMAP access).
