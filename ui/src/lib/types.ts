export type DataKind = "mail" | "files" | "contacts" | "calendar";
export type KindState = "notconfigured" | "never" | "ok" | "error" | "running" | "cancelled";
export type Provider =
  | "yandex"
  | "mailru"
  | "gmail"
  | "outlook"
  | "yahoo"
  | "icloud"
  | "gmx"
  | "webde"
  | "tonline"
  | "freenet"
  | "posteo"
  | "mailboxorg"
  | "oneandone"
  | "sapo"
  | "clix"
  | "netcabo"
  | "terra"
  | "movistar"
  | "orange"
  | "zoho"
  | "generic";
export type Locale = "system" | "ru" | "en" | "pt" | "es" | "de";
export type TlsMode = "implicit" | "start_tls" | "plain";
export type FilesMode = "web_dav" | "yandex_rest";
export type RunTrigger = "manual" | "schedule" | "cli" | "restore" | "verify";
export type RunStatus = "running" | "success" | "partial" | "failed" | "cancelled";
export type ScheduleMode = "daily" | "weekly" | "monthly" | "everyhours";
export type Theme = "system" | "light" | "dark";
export type SecretsBackend = "auto" | "os_keyring" | "encrypted_file";
export type ImapAuth = "password" | "oauth2";
export type SmtpTls = "starttls" | "implicit" | "none";
export type NotifyMode = "never" | "always" | "errors";
export type SecretKind = "mail" | "files" | "contacts" | "calendar" | "smtp";

export interface ImapConfig {
  host: string;
  port: number;
  security: TlsMode;
  username: string | null;
  auth: ImapAuth;
}

export interface WebDavConfig {
  url: string;
  username: string | null;
}

export interface DavConfig {
  url: string;
}

export interface Account {
  id: number;
  email: string;
  displayName: string | null;
  provider: Provider;
  enabled: boolean;
  imap: ImapConfig;
  webdav: WebDavConfig;
  filesMode: FilesMode;
  caldav: DavConfig;
  carddav: DavConfig;
  createdAt: string;
  updatedAt: string;
}

export interface SecretPresence {
  mail: boolean;
  files: boolean;
  contacts: boolean;
  calendar: boolean;
}

export interface AccountStatus {
  kind: DataKind;
  state: KindState;
  lastError: string | null;
  lastSuccessAt: string | null;
  lastRunId: string | null;
}

export interface MailStats {
  count: number;
  bytes: number;
  lastBackupAt: string | null;
}

export interface AccountView {
  account: Account;
  secrets: SecretPresence;
  statuses: AccountStatus[];
  mail: MailStats;
}

export interface SecretInput {
  mail?: string | null;
  files?: string | null;
  contacts?: string | null;
  calendar?: string | null;
}

export interface AccountDraft {
  email: string;
  displayName?: string | null;
  provider?: Provider;
  enabled: boolean;
  imap: ImapConfig;
  webdav: WebDavConfig;
  filesMode: FilesMode;
  caldav: DavConfig;
  carddav: DavConfig;
  secrets?: SecretInput;
}

export interface RunStats {
  mailItems: number;
  files: number;
  contacts: number;
  calendar: number;
  bytes: number;
  skipped: number;
  errors: number;
}

export interface BackupRun {
  id: string;
  trigger: RunTrigger;
  status: RunStatus;
  startedAt: string;
  finishedAt: string | null;
  accountsTotal: number;
  accountsDone: number;
  accountsFailed: number;
  error: string | null;
  stats: RunStats | null;
}

export interface RunAccount {
  runId: string;
  accountId: number;
  email: string;
  status: RunStatus;
  startedAt: string | null;
  finishedAt: string | null;
  error: string | null;
  stats: RunStats | null;
}

export interface RunDetails {
  run: BackupRun;
  accounts: RunAccount[];
}

export interface Snapshot {
  id: string;
  accountId: number;
  runId: string | null;
  createdAt: string;
  manifestPath: string;
  itemsCount: number;
  totalBytes: number;
}

export interface SmtpConfig {
  enabled: boolean;
  host: string;
  port: number;
  tls: SmtpTls;
  username: string;
  from: string;
  to: string;
  notify: NotifyMode;
}

export interface ScheduleSpec {
  enabled: boolean;
  mode: ScheduleMode;
  time: string;
  weekdays: number[];
  dayOfMonth: number;
  everyHours: number;
  runWhenLoggedOut: boolean;
}

export interface RetentionPolicy {
  deletedRemoteDays: number | null;
  keepFileVersions: number;
  keepSnapshots: number;
}

export interface RetentionRule {
  id: number;
  accountId: number | null;
  kind: DataKind | null;
  folder: string | null;
  deletedRemoteDays: number | null;
  enabled: boolean;
}

export interface S3Config {
  enabled: boolean;
  endpoint: string;
  region: string;
  bucket: string;
  prefix: string;
  accessKey: string;
  pathStyle: boolean;
}

export interface Settings {
  archiveDir: string;
  theme: Theme;
  locale: Locale;
  maxParallelAccounts: number;
  schedule: ScheduleSpec;
  smtp: SmtpConfig;
  retention: RetentionPolicy;
  verifyFiles: boolean;
  compressArchive: boolean;
  encryptArchive: boolean;
  s3: S3Config;
  autostart: boolean;
  minimizeToTray: boolean;
  secretsBackend: SecretsBackend;
  oauthClientId: string;
  lockEnabled: boolean;
  lockTimeoutMinutes: number;
}

export interface ArchiveQuery {
  accountId: number;
  kind?: DataKind | null;
  folder?: string | null;
  text?: string | null;
  subject?: string | null;
  from?: string | null;
  to?: string | null;
  dateFrom?: string | null;
  dateTo?: string | null;
  limit?: number;
  offset?: number;
  sort?: string | null;
}

export interface ArchiveItemSummary {
  id: number;
  kind: DataKind;
  remoteId: string;
  scope: string;
  relativePath: string;
  subject: string | null;
  from: string | null;
  to: string | null;
  sentAt: string | null;
  sizeBytes: number;
  hasAttachments: boolean;
  preview: string | null;
  legalHold: boolean;
}

export interface ArchiveSearchPage {
  total: number;
  items: ArchiveItemSummary[];
}

export interface ArchiveFolderSummary {
  scope: string;
  count: number;
  bytes: number;
}

export interface ArchiveAttachment {
  index: number;
  name: string;
  contentType: string;
  size: number;
}

export interface ArchiveMessageDetail {
  item: ArchiveItemSummary;
  subject: string | null;
  from: string | null;
  to: string | null;
  date: string | null;
  text: string | null;
  html: string | null;
  attachments: ArchiveAttachment[];
}

export interface ArchiveExportRequest {
  accountId: number;
  remoteIds: string[];
  format: "eml" | "mbox" | "vcf" | "ics" | "raw";
}

export interface ArchiveExport {
  filename: string;
  mime: string;
  base64: string;
}

export interface RestoreRequest {
  sourceAccountId: number;
  snapshotId?: string | null;
  remoteIds?: string[];
  targetEmail: string;
  targetProvider?: Provider;
  targetImap?: ImapConfig | null;
  targetWebdav?: WebDavConfig | null;
  targetCaldav?: DavConfig | null;
  targetCarddav?: DavConfig | null;
  kinds: DataKind[];
  secrets: SecretInput;
}

export interface RestoreJob {
  id: string;
  sourceAccountId: number;
  snapshotId: string | null;
  targetEmail: string;
  status: RunStatus;
  startedAt: string;
  finishedAt: string | null;
  error: string | null;
  totalItems: number;
  doneItems: number;
  failedItems: number;
}

export interface VerifyFinding {
  accountId: number;
  email: string;
  kind: DataKind;
  relativePath: string;
  expectedSha256: string;
  actualSha256: string | null;
  status: "ok" | "corrupt" | "missing" | "skipped";
  message: string | null;
}

export interface VerifyReport {
  id: string;
  startedAt: string;
  finishedAt: string | null;
  includeFiles: boolean;
  checked: number;
  ok: number;
  corrupt: number;
  missing: number;
  skipped: number;
  findings: VerifyFinding[];
}

export interface AppInfo {
  version: string;
  dataDir: string;
  archiveDir: string;
  os: string;
  secretBackend: string;
  portable: boolean;
  systemLocale: string;
}

export interface DiskSpace {
  totalBytes: number;
  freeBytes: number;
  availableBytes: number;
}

export interface ServiceStatus {
  installed: boolean;
  running: boolean;
  state: string;
  account: string | null;
  binaryPath: string | null;
  error: string | null;
}

export interface ServiceOperation {
  status: ServiceStatus;
  message: string;
}

export interface TestResult {
  kind: DataKind;
  ok: boolean;
  error: string | null;
}

export interface ImportReport {
  created: number;
  updated: number;
  skipped: number;
  errors: string[];
  warning: string;
}

export interface ActiveRun {
  runId: string;
  trigger: RunTrigger;
  startedAt: string;
  accountIds: number[];
  emails: string[];
  cancelling: boolean;
}

export interface BackupProgress {
  type: "backup_progress";
  runId: string;
  accountId: number | null;
  email: string | null;
  kind: DataKind | null;
  phase: string;
  current: number;
  total: number | null;
  message: string | null;
}

export interface RestoreProgressEvent {
  type: "restore_progress";
  jobId: string;
  current: number;
  total: number;
  message: string | null;
}

export interface RestoreDoneEvent {
  type: "restore_done";
  jobId: string;
  status: RunStatus;
  done: number;
  failed: number;
  error: string | null;
}

export interface VerifyDoneEvent {
  type: "verify_done";
  report: VerifyReport;
}

export interface BackupDoneEvent {
  type: "backup_done";
  runId: string;
  status: RunStatus;
  accountsDone: number;
  accountsFailed: number;
  stats: RunStats;
}

export interface BackupErrorEvent {
  type: "backup_error";
  runId: string;
  accountId: number;
  email: string;
  kind: DataKind | null;
  message: string;
}

export interface BackupAccountDoneEvent {
  type: "backup_account_done";
  runId: string;
  accountId: number;
  email: string;
  status: RunStatus;
  error: string | null;
}

export const DATA_KINDS: DataKind[] = ["mail", "files", "contacts", "calendar"];

export interface ProviderPreset {
  id: Provider;
  name: string;
  region: "global" | "germany" | "portugal" | "spain" | "russia";
  imapHost: string;
  imapPort: number;
  security: TlsMode;
  smtpHost: string;
  smtpPort: number;
  auth: string;
}

/** Curated IMAP directory used by the account form and Settings reference. */
export const PROVIDERS: ProviderPreset[] = [
  { id: "gmail", name: "Gmail", region: "global", imapHost: "imap.gmail.com", imapPort: 993, security: "implicit", smtpHost: "smtp.gmail.com", smtpPort: 465, auth: "App password / OAuth 2.0" },
  { id: "outlook", name: "Outlook / Microsoft 365", region: "global", imapHost: "outlook.office365.com", imapPort: 993, security: "implicit", smtpHost: "smtp.office365.com", smtpPort: 587, auth: "OAuth 2.0 / app password" },
  { id: "yahoo", name: "Yahoo Mail", region: "global", imapHost: "imap.mail.yahoo.com", imapPort: 993, security: "implicit", smtpHost: "smtp.mail.yahoo.com", smtpPort: 465, auth: "App password" },
  { id: "icloud", name: "iCloud Mail", region: "global", imapHost: "imap.mail.me.com", imapPort: 993, security: "implicit", smtpHost: "smtp.mail.me.com", smtpPort: 587, auth: "App-specific password" },
  { id: "zoho", name: "Zoho Mail", region: "global", imapHost: "imap.zoho.com", imapPort: 993, security: "implicit", smtpHost: "smtp.zoho.com", smtpPort: 465, auth: "App password" },
  { id: "gmx", name: "GMX", region: "germany", imapHost: "imap.gmx.net", imapPort: 993, security: "implicit", smtpHost: "mail.gmx.net", smtpPort: 587, auth: "App password" },
  { id: "webde", name: "WEB.DE", region: "germany", imapHost: "imap.web.de", imapPort: 993, security: "implicit", smtpHost: "smtp.web.de", smtpPort: 587, auth: "App password" },
  { id: "tonline", name: "T-Online", region: "germany", imapHost: "secureimap.t-online.de", imapPort: 993, security: "implicit", smtpHost: "securesmtp.t-online.de", smtpPort: 465, auth: "Passwort / App-Passwort" },
  { id: "freenet", name: "Freenet Mail", region: "germany", imapHost: "mx.freenet.de", imapPort: 993, security: "implicit", smtpHost: "mx.freenet.de", smtpPort: 587, auth: "Passwort" },
  { id: "posteo", name: "Posteo", region: "germany", imapHost: "imap.posteo.de", imapPort: 993, security: "implicit", smtpHost: "smtp.posteo.de", smtpPort: 465, auth: "Passwort" },
  { id: "mailboxorg", name: "mailbox.org", region: "germany", imapHost: "imap.mailbox.org", imapPort: 993, security: "implicit", smtpHost: "smtp.mailbox.org", smtpPort: 465, auth: "Passwort" },
  { id: "oneandone", name: "1&1 / IONOS", region: "germany", imapHost: "imap.1und1.de", imapPort: 993, security: "implicit", smtpHost: "smtp.1und1.de", smtpPort: 587, auth: "Passwort" },
  { id: "sapo", name: "SAPO Mail", region: "portugal", imapHost: "imap.sapo.pt", imapPort: 993, security: "implicit", smtpHost: "smtp.sapo.pt", smtpPort: 465, auth: "SAPO Mail Premium / palavra-passe" },
  { id: "clix", name: "Clix / mail.pt", region: "portugal", imapHost: "imap.clix.pt", imapPort: 143, security: "start_tls", smtpHost: "smtp.clix.pt", smtpPort: 587, auth: "Palavra-passe" },
  { id: "netcabo", name: "NOS Netcabo", region: "portugal", imapHost: "imap.netcabo.pt", imapPort: 993, security: "implicit", smtpHost: "smtp.netcabo.pt", smtpPort: 587, auth: "Palavra-passe" },
  { id: "terra", name: "Terra Mail", region: "spain", imapHost: "imap4.terra.es", imapPort: 143, security: "start_tls", smtpHost: "mailhost.terra.es", smtpPort: 25, auth: "Contraseña" },
  { id: "movistar", name: "Movistar Mail", region: "spain", imapHost: "imap.movistar.es", imapPort: 143, security: "start_tls", smtpHost: "smtp.movistar.es", smtpPort: 587, auth: "Contraseña" },
  { id: "orange", name: "Orange España", region: "spain", imapHost: "imap.orange.es", imapPort: 993, security: "implicit", smtpHost: "smtp.orange.es", smtpPort: 587, auth: "Contraseña" },
  { id: "yandex", name: "Яндекс 360", region: "russia", imapHost: "imap.yandex.ru", imapPort: 993, security: "implicit", smtpHost: "smtp.yandex.ru", smtpPort: 465, auth: "Пароль приложения" },
  { id: "mailru", name: "Mail.ru", region: "russia", imapHost: "imap.mail.ru", imapPort: 993, security: "implicit", smtpHost: "smtp.mail.ru", smtpPort: 465, auth: "Пароль приложения" },
  { id: "generic", name: "Другой IMAP/DAV", region: "global", imapHost: "", imapPort: 993, security: "implicit", smtpHost: "", smtpPort: 587, auth: "" }
];

export const PROVIDER_LABEL: Record<Provider, string> = Object.fromEntries(
  PROVIDERS.map((provider) => [provider.id, provider.name])
) as Record<Provider, string>;

export const KIND_LABEL: Record<DataKind, { ru: string; en: string }> = {
  mail: { ru: "Почта", en: "Mail" },
  files: { ru: "Файлы", en: "Files" },
  contacts: { ru: "Контакты", en: "Contacts" },
  calendar: { ru: "Календарь", en: "Calendar" }
};

export function defaultImap(provider: Provider): ImapConfig {
  const preset = PROVIDERS.find((item) => item.id === provider);
  if (!preset) {
    return {
      host: "",
      port: 993,
      security: "implicit",
      username: null,
      auth: "password"
    };
  }
  return {
    host: preset.imapHost,
    port: preset.imapPort,
    security: preset.security,
    username: null,
    auth: provider === "gmail" ? "oauth2" : "password"
  };
}

export function defaultWebdav(provider: Provider): WebDavConfig {
  if (provider === "yandex") return { url: "https://webdav.yandex.ru/", username: null };
  if (provider === "mailru") return { url: "https://webdav.cloud.mail.ru/", username: null };
  return { url: "", username: null };
}

export function defaultCaldav(provider: Provider): DavConfig {
  if (provider === "yandex") return { url: "https://caldav.yandex.ru/" };
  if (provider === "mailru") return { url: "https://calendar.mail.ru/" };
  return { url: "" };
}

export function defaultCarddav(provider: Provider): DavConfig {
  if (provider === "yandex") return { url: "https://carddav.yandex.ru/" };
  if (provider === "mailru") return { url: "https://carddav.mail.ru/" };
  return { url: "" };
}
