# Google OAuth Verification — MailBackup-Rust

This is a developer checklist, not legal advice. Official references:

- [OAuth 2.0 for Desktop Apps](https://developers.google.com/identity/protocols/oauth2/native-app?hl=en)
- [Restricted scope verification](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification?hl=en)
- [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy)
- [Google Workspace user data and developer policy](https://developers.google.com/workspace/workspace-api-user-data-developer-policy?hl=en)
- [Manage app audience / publishing status](https://support.google.com/cloud/answer/15549945?hl=en)

## Current project status

- OAuth client type: **Desktop app** (`installed` JSON, not Web Application).
- Built-in Client ID/Secret: injected at build time (GitHub Actions
  secrets/variables for releases) and embedded in MailBackup-Rust binaries so
  users do not create their own client. Credentials are not stored in the
  public repository.
- Google Cloud publishing status: **Testing**.
- Public website/domain for verification: **not available yet**.
- Scope requested: `openid email https://mail.google.com/`.
- Data architecture: local desktop app. Email content, attachments and account
  addresses are not sent to a MailBackup-Rust developer server. Optional
  S3/WebDAV/CalDAV/CardDAV destinations are configured by the user.

While the project remains Testing, only Test users can sign in and refresh
tokens have a limited lifetime (about seven days for External/Testing). Testing
is sufficient for development and a small pilot, but not for a public GitHub
release.

## Restricted scope `https://mail.google.com/`

This is a restricted Gmail scope granting broad mailbox access. Before asking
any Google account outside an exception (personal use, Testing test users,
Internal Workspace, etc.) for this scope, the project must complete the
restricted-scope verification process.

Required preparation:

1. Declare all scopes in Cloud Console → Google Auth Platform → Data Access.
2. Explain why a narrower scope is insufficient. IMAP XOAUTH2 uses
   `https://mail.google.com/`; MailBackup-Rust needs it for mail archiving and
   IMAP APPEND restore. The backup/restore mechanism is intentionally unchanged.
3. Confirm the permitted application type for the Gmail scope.
4. Complete brand verification and restricted-scope verification.
5. Provide a demonstration video and any additional information requested in
   the Verification Center.
6. Complete a security assessment if Google determines it applies (see below).

## Publishing status: Testing vs Production

| Status | Who can authorize | Refresh token | Use |
|---|---|---|---|
| External + Testing | Test users only | Limited, typically ~7 days | Development / limited pilot |
| External + Production | Any Google account, subject to verification | Long-lived until revocation/expiry conditions | Public release |
| Internal (Workspace) | Users of the developer's Workspace organization | Long-lived | Organization-only app |

Moving the project to Production and requesting verification are Google Cloud
Console tasks outside the source repository.

## Demonstration video

For restricted-scope verification, prepare an **Unlisted** YouTube video that:

- shows the complete Google consent flow in English;
- shows the app name **MailBackup-Rust** on the consent screen;
- shows the OAuth Client ID in the browser address bar;
- demonstrates the functionality enabled by each requested sensitive/restricted
  scope, including Gmail backup and restore;
- uses a test account and avoids exposing real personal mail.

## Homepage, Privacy Policy and Terms of Service

The verification process requires a publicly accessible application home page
and a Privacy Policy on the **same domain**, with domain ownership verified in
Google Search Console. The home page must describe the application and link to
the Privacy Policy. Terms of Service are listed as optional by the official
verification page but are recommended for a public desktop release.

The Privacy Policy must accurately disclose how Google user data is accessed,
used, stored and shared, including:

- Gmail messages/attachments are processed and stored locally on the user's
  device;
- no email content is transmitted to MailBackup-Rust developer servers;
- optional user-configured S3/WebDAV/Calendar/Contact destinations and the fact
  that the developer does not operate those destinations;
- no sale of Google user data, no advertising use, no human reading of mail;
- retention/deletion by the user (local archive deletion, revoking Google
  access, and any built-in retention controls);
- OAuth tokens are stored locally in the configured secret vault and are not
  included in the archive or logs.

A public site/domain is currently missing, so Production verification is an
external blocker. Code changes can still be tested in Testing mode.

## Security Assessment (CASA)

Google's restricted-scope requirements state that apps which access restricted
data from or through a third-party server must undergo an annual security
assessment by a Google-approved assessor (CASA / App Defense Alliance). A
purely local desktop architecture with no developer-operated server and no
transfer of mail content is a strong basis for arguing that this requirement
does not apply, **but Google makes the final determination**. Do not treat the
local architecture as an automatic exemption.

Before public release:

- have the privacy/security architecture reviewed against Google's policy;
- ask Google through the Verification Center whether CASA applies to this
  device-only client;
- keep the local-only architecture intact: no server-side mail proxy, no cloud
  sync of content, no telemetry containing mail or token data, no crash dumps
  with mail content;
- if any server component is introduced later, budget for an annual CASA
  assessment.

## Data localness

The unified OAuth client does not change how mail is stored. Gmail IMAP data is
written to the archive directory selected by the user. The developer has no
server endpoint that receives the archive or message content. Google's OAuth
token endpoint and Gmail IMAP are contacted directly by the local application.
This supports a truthful "local storage" statement in the Privacy Policy and
keeps the application compatible with Google's Limited Use requirements.
