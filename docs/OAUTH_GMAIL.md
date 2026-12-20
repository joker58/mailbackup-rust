# Gmail OAuth 2.0 (IMAP)

MailBackup-Rust can collect Gmail through OAuth 2.0 without an app password.
The desktop app uses Google's installed-app loopback flow and authenticates
IMAP with SASL XOAUTH2. A short-lived access token is obtained from the stored
refresh token before every mail run.

This currently covers **mail collection over IMAP**. OAuth for SMTP
notifications, Outlook/Microsoft 365 and Yandex is not included.

## One-time Google Cloud setup

OAuth client credentials belong to the person/company using the app, so they
must be created once in Google Cloud Console:

1. Open <https://console.cloud.google.com/> and create or select a project.
2. **APIs & Services → Library** → find **Gmail API** → **Enable**.
3. **APIs & Services → OAuth consent screen**:
   - choose **External** (or **Internal** for a Google Workspace organization);
   - fill in the app name and support e-mail;
   - under **Data access / Scopes**, add `https://mail.google.com/`
     (Gmail API scope) if it is not already listed;
   - add your Gmail address under **Test users** while the app is in **Testing**
     status.
4. **APIs & Services → Credentials → Create credentials → OAuth client ID**:
   - application type: **Desktop app**;
   - no redirect URI needs to be added — the app listens on
     `http://127.0.0.1:<random port>` during sign-in;
   - copy the **Client ID** and **Client secret**.

> Google returns an authorization code only to accounts listed as test users
> while the OAuth consent screen is in **Testing**. For an External app in
> Testing, Google limits refresh tokens to about seven days. After that period
> the app must be re-authorized; publishing the consent screen avoids that
> expiry but may require verification for the restricted Gmail scope.

## Configure MailBackup-Rust

1. **Settings → OAuth 2.0 (Gmail)**:
   - fastest way: click **Загрузить JSON клиента Google** (Load Google client
     JSON) and select the downloaded `client_secret_*.json` file for the
     **Desktop app** OAuth client. The app stores the Client ID in settings
     and the Client Secret in the configured secret vault;
   - alternatively paste the **Google OAuth Client ID** and **Client Secret**
     manually and use the save buttons. The secret is never written to SQLite.

   For security, a saved Client Secret is never sent back to the UI: the
   password field stays empty after loading JSON, and the card shows a
   **Client Secret saved** badge. Typing a new value replaces the stored
   secret.
2. **Accounts → add or edit a Gmail account**:
   - provider: **Gmail**, server `imap.gmail.com`, port `993`, SSL/TLS;
   - **IMAP authentication**: **OAuth 2.0 (Google)**;
   - click **Войти через Google** (Sign in with Google). The system browser
     opens; choose the same Gmail account and grant access;
   - for a new account, clicking the normal **Save** button also starts the
     Google sign-in automatically.
3. Enable IMAP in Gmail: **Settings → Forwarding and POP/IMAP → Enable IMAP**.

The browser returns to a local page (`127.0.0.1`) and the app verifies the
authorized account e-mail, stores the refresh token and tests the IMAP
connection. The **Test connection** button uses the same OAuth credential
exchange.

## Server / Windows service mode

Sign in once in the GUI using the same data directory that the service uses.
The service then refreshes access tokens on its own: it reads the OAuth client
ID from the settings database, the client secret and the account refresh token
from the secret vault, and calls the Google token endpoint while running
headless.

For the virtual service account (`NT SERVICE\MailBackupService`) the secret
backend must be **Encrypted file** (the default), not Windows Credential
Manager. See [SERVER_MODE.md](SERVER_MODE.md).

If the refresh token is revoked, expires (Testing mode), or the Google account
password changes, the scheduled run reports an OAuth error. Open the account
in the GUI, click **Переподключить Google** (Reconnect Google) under the same
data directory, and restart the service if it uses a different data directory.

## Security notes

- The Client Secret is kept only in the secret store (global slot) and the
  refresh token only in the account's mail secret slot. Neither is written to
  SQLite, archive files or logs.
- The access token is kept in memory for the duration of a run/probe and sent
  only to `imap.gmail.com` in the XOAUTH2 SASL exchange.
- The loopback listener binds to `127.0.0.1` on a random port and validates a
  random `state` value before exchanging the authorization code.
- Requested scopes: `openid email` (to verify the chosen Google account) and
  `https://mail.google.com/` (Gmail IMAP access).
