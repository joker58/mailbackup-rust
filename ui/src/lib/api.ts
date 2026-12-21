import { invoke } from "@tauri-apps/api/core";
import type {
  AccountDraft,
  AccountView,
  ActiveRun,
  AppInfo,
  ArchiveExport,
  ArchiveExportRequest,
  ArchiveFolderSummary,
  ArchiveMessageDetail,
  ArchiveQuery,
  ArchiveSearchPage,
  BackupRun,
  DataKind,
  DiskSpace,
  ImportReport,
  RetentionRule,
  RestoreJob,
  RestoreRequest,
  RunDetails,
  SecretKind,
  SecretPresence,
  ServiceOperation,
  ServiceStatus,
  Settings,
  Snapshot,
  TestResult,
  VerifyReport
} from "./types";

export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function guard<T>(promise: Promise<T>): Promise<T> {
  if (!isTauri()) {
    return Promise.reject(
      new Error(
        "Интерфейс запущен вне Tauri. Запустите `npm run tauri dev` (или собранное приложение)."
      )
    );
  }
  return promise;
}

export const api = {
  appInfo: () => guard(invoke<AppInfo>("get_app_info")),
  listAccounts: () => guard(invoke<AccountView[]>("list_accounts")),
  getAccount: (accountId: number) => guard(invoke<AccountView>("get_account", { accountId })),
  saveAccount: (draft: AccountDraft) =>
    guard(invoke<AccountView>("save_account", { draft })),
  deleteAccount: (accountId: number, deleteArchive: boolean) =>
    guard(invoke<void>("delete_account", { accountId, deleteArchive })),
  setSecret: (accountId: number, kind: SecretKind, value: string | null) =>
    guard(invoke<SecretPresence>("set_secret", { accountId, kind, value })),
  testConnection: (accountId: number, kinds: DataKind[]) =>
    guard(invoke<TestResult[]>("test_connection", { accountId, kinds })),
  importAccounts: (content: string) =>
    guard(invoke<ImportReport>("import_accounts", { content })),
  exportTemplate: () => guard(invoke<string>("export_template")),
  exportRestoreTemplate: () => guard(invoke<string>("export_restore_template")),
  getSettings: () => guard(invoke<Settings>("get_settings")),
  getDiskSpace: () => guard(invoke<DiskSpace>("get_disk_space")),
  exportDashboardXlsx: () => guard(invoke<string>("export_dashboard_xlsx")),
  serviceStatus: () => guard(invoke<ServiceStatus>("service_status")),
  isElevated: () => guard(invoke<boolean>("is_elevated")),
  restartElevated: () => guard(invoke<void>("restart_elevated")),
  serviceInstall: (
    account: string,
    password: string,
    dataDir: string,
    archiveDir: string,
    virtualAccount: boolean
  ) =>
    guard(
      invoke<ServiceOperation>("service_install", {
        account,
        password,
        dataDir,
        archiveDir,
        virtualAccount
      })
    ),
  serviceControl: (action: "start" | "stop" | "restart") =>
    guard(invoke<ServiceOperation>("service_control", { action })),
  serviceUninstall: () => guard(invoke<ServiceOperation>("service_uninstall")),
  saveSettings: (settings: Settings) =>
    guard(invoke<Settings>("save_settings", { settings })),
  connectGmailOAuth: (accountId: number) =>
    guard(invoke<void>("connect_gmail_oauth", { accountId })),
  oauthClientSecretPresent: () =>
    guard(invoke<boolean>("oauth_client_secret_present")),
  oauthBuiltinClientAvailable: () =>
    guard(invoke<boolean>("oauth_builtin_client_available")),
  setOAuthClientSecret: (secret: string | null) =>
    guard(invoke<void>("set_oauth_client_secret", { secret })),
  importOAuthClientJson: (content: string) =>
    guard(invoke<Settings>("import_oauth_client_json", { content })),
  resetOAuthClient: () => guard(invoke<Settings>("reset_oauth_client")),
  appLockStatus: () => guard(invoke<boolean>("app_lock_status")),
  configureAppLock: (enabled: boolean, timeoutMinutes: number, password: string | null) =>
    guard(
      invoke<Settings>("configure_app_lock", { enabled, timeoutMinutes, password })
    ),
  verifyAppLock: (password: string) =>
    guard(invoke<boolean>("verify_app_lock", { password })),
  startBackup: (accountIds: number[]) =>
    guard(invoke<string>("start_backup", { accountIds })),
  stopBackup: (runId: string) => guard(invoke<boolean>("stop_backup", { runId })),
  activeRuns: () => guard(invoke<ActiveRun[]>("active_runs")),
  listRuns: (limit = 50) => guard(invoke<BackupRun[]>("list_runs", { limit })),
  runDetails: (runId: string) => guard(invoke<RunDetails>("run_details", { runId })),
  listSnapshots: (accountId: number) =>
    guard(invoke<Snapshot[]>("list_snapshots", { accountId })),
  startRestore: (request: RestoreRequest) =>
    guard(invoke<string>("start_restore", { request })),
  startRestoreBatch: (content: string) =>
    guard(invoke<string[]>("start_restore_batch", { content })),
  stopRestore: (jobId: string) => guard(invoke<boolean>("stop_restore", { jobId })),
  listRestoreJobs: (limit = 50) =>
    guard(invoke<RestoreJob[]>("list_restore_jobs", { limit })),
  getRestoreJob: (jobId: string) =>
    guard(invoke<RestoreJob | null>("get_restore_job", { jobId })),
  startVerify: (accountIds: number[], includeFiles: boolean) =>
    guard(invoke<string>("start_verify", { accountIds, includeFiles })),
  listVerifyRuns: (limit = 30) =>
    guard(invoke<VerifyReport[]>("list_verify_runs", { limit })),
  getVerifyReport: (runId: string) =>
    guard(invoke<VerifyReport>("get_verify_report", { runId })),
  markForRedownload: (runId: string) =>
    guard(invoke<number>("mark_for_redownload", { runId })),
  nextScheduledRun: () =>
    guard(invoke<string | null>("next_scheduled_run")),
  installOsSchedule: () => guard(invoke<string>("install_os_schedule")),
  removeOsSchedule: () => guard(invoke<string>("remove_os_schedule")),
  osScheduleStatus: () => guard(invoke<string>("os_schedule_status")),
  setSmtpPassword: (password: string | null) =>
    guard(invoke<void>("set_smtp_password", { password })),
  setS3Password: (password: string | null) =>
    guard(invoke<void>("set_s3_password", { password })),
  s3Sync: () => guard(invoke<[number, number] | null>("s3_sync")),
  saveExportFile: (
    filename: string,
    contentBase64: string,
    filterName: string,
    extensions: string[],
    defaultPath: string | null
  ) =>
    guard(
      invoke<string | null>("save_export_file", {
        filename,
        contentBase64,
        filterName,
        extensions,
        defaultPath
      })
    ),
  archiveFolders: (accountId: number, kind: DataKind) =>
    guard(invoke<ArchiveFolderSummary[]>("archive_folders", { accountId, kind })),
  archiveSearch: (query: ArchiveQuery) =>
    guard(invoke<ArchiveSearchPage>("archive_search", { query })),
  archiveMessage: (accountId: number, remoteId: string) =>
    guard(invoke<ArchiveMessageDetail>("archive_message", { accountId, remoteId })),
  archiveAttachment: (accountId: number, remoteId: string, attachmentIndex: number) =>
    guard(invoke<string>("archive_attachment", { accountId, remoteId, attachmentIndex })),
  archiveExport: (request: ArchiveExportRequest) =>
    guard(invoke<ArchiveExport>("archive_export", { request })),
  archiveSetLegalHold: (accountId: number, remoteIds: string[], hold: boolean) =>
    guard(invoke<number>("archive_set_legal_hold", { accountId, remoteIds, hold })),
  archiveReindex: (accountId: number) =>
    guard(invoke<number>("archive_reindex", { accountId })),
  listRetentionRules: () => guard(invoke<RetentionRule[]>("list_retention_rules")),
  saveRetentionRule: (rule: RetentionRule) =>
    guard(invoke<RetentionRule>("save_retention_rule", { rule })),
  deleteRetentionRule: (id: number) => guard(invoke<void>("delete_retention_rule", { id })),
  openArchiveFolder: () => guard(invoke<string>("open_archive_folder")),
  shutdown: () => guard(invoke<void>("shutdown"))
};

const LAST_EXPORT_DIR = "mailbackup.lastExportDir";

function directoryOf(path: string): string {
  const index = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  return index > 0 ? path.slice(0, index) : "";
}

function joinForDialog(directory: string, filename: string): string {
  if (!directory) return filename;
  const separator = directory.includes("\\") ? "\\" : "/";
  return `${directory.replace(/[\\/]+$/, "")}${separator}${filename}`;
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk));
  }
  return btoa(binary);
}

async function saveBytes(
  filename: string,
  base64: string,
  filterName: string,
  extensions: string[]
): Promise<string | null> {
  const directory = localStorage.getItem(LAST_EXPORT_DIR) ?? "";
  const saved = await api.saveExportFile(
    filename,
    base64,
    filterName,
    extensions,
    directory ? joinForDialog(directory, filename) : null
  );
  if (saved) {
    const parent = directoryOf(saved);
    if (parent) localStorage.setItem(LAST_EXPORT_DIR, parent);
  }
  return saved;
}

/** Native “Save as…” dialog for a text document (CSV templates). */
export async function saveTextFile(
  filename: string,
  content: string,
  filterName = "Текстовые файлы",
  extensions: string[] = ["txt", "csv"]
): Promise<string | null> {
  const bytes = new TextEncoder().encode(content);
  return saveBytes(filename, bytesToBase64(bytes), filterName, extensions);
}

/** Native “Save as…” dialog for an already base64-encoded binary export. */
export function saveBase64File(
  filename: string,
  _mime: string,
  base64: string,
  filterName: string,
  extensions: string[]
): Promise<string | null> {
  return saveBytes(filename, base64, filterName, extensions);
}
