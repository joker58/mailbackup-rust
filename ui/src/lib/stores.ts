import { get, writable } from "svelte/store";
import { api } from "./api";
import { locale } from "./i18n";
import { translateLegacy } from "./legacy-i18n";
import { applyTheme } from "./theme";
import type {
  AccountView,
  ActiveRun,
  AppInfo,
  BackupErrorEvent,
  BackupAccountDoneEvent,
  BackupProgress,
  BackupDoneEvent,
  DataKind,
  RestoreDoneEvent,
  RestoreProgressEvent,
  Settings,
  Theme,
  VerifyDoneEvent,
  VerifyReport
} from "./types";

export const accounts = writable<AccountView[]>([]);
export const settings = writable<Settings | null>(null);
export const appInfo = writable<AppInfo | null>(null);
export const activeRuns = writable<ActiveRun[]>([]);
export const theme = writable<Theme>("system");

export interface LiveProgress {
  runId: string;
  email: string;
  kind: DataKind | null;
  phase: string;
  current: number;
  total: number | null;
  message: string | null;
  error?: string | null;
  /** Live phase plus account-level terminal state. */
  status?: "running" | "ok" | "error" | "cancelled";
  updatedAt: number;
}

export const live = writable<Record<string, LiveProgress>>({});
export const restoreLive = writable<Record<string, RestoreProgressEvent & { status?: string }>>({});
export const verifyLive = writable<{ runId: string; current: number; total: number; message: string | null } | null>(
  null
);
export const lastVerifyReport = writable<VerifyReport | null>(null);

export interface Toast {
  id: number;
  kind: "info" | "success" | "error" | "warning";
  message: string;
  detail?: string;
}

export const toasts = writable<Toast[]>([]);
let toastId = 0;

export function toast(
  message: string,
  kind: Toast["kind"] = "info",
  detail?: string,
  timeout = 5000
): void {
  const id = ++toastId;
  const lang = get(locale);
  const localized = translateLegacy(message, lang);
  const localizedDetail = detail ? translateLegacy(detail, lang) : detail;
  toasts.update((items) => [
    ...items,
    { id, kind, message: localized, detail: localizedDetail }
  ]);
  setTimeout(() => {
    toasts.update((items) => items.filter((item) => item.id !== id));
  }, timeout);
}

export function dismissToast(id: number): void {
  toasts.update((items) => items.filter((item) => item.id !== id));
}

export async function refreshAccounts(): Promise<AccountView[]> {
  const list = await api.listAccounts();
  accounts.set(list);
  return list;
}

export async function refreshAccountView(accountId: number): Promise<AccountView | null> {
  try {
    const view = await api.getAccount(accountId);
    accounts.update((list) =>
      list.some((item) => item.account.id === accountId)
        ? list.map((item) => (item.account.id === accountId ? view : item))
        : [...list, view]
    );
    return view;
  } catch {
    return null;
  }
}

export async function refreshActiveRuns(): Promise<ActiveRun[]> {
  const list = await api.activeRuns();
  activeRuns.set(list);
  return list;
}

export async function loadSettings(): Promise<Settings | null> {
  try {
    const loaded = await api.getSettings();
    settings.set(loaded);
    theme.set(loaded.theme);
    applyTheme(loaded.theme);
    return loaded;
  } catch (error) {
    console.warn("settings load failed", error);
    return null;
  }
}

export function accountStatus(view: AccountView, kind: DataKind) {
  return (
    view.statuses.find((status) => status.kind === kind) ?? {
      kind,
      state: view.secrets[kind] ? "never" : "notconfigured",
      lastError: null,
      lastSuccessAt: null,
      lastRunId: null
    }
  );
}

export function liveKey(email: string, kind: DataKind): string {
  return `${email}:${kind}`;
}

export function handleServiceEvent(event: unknown): void {
  if (!event || typeof event !== "object") return;
  const type = (event as { type?: string }).type;
  switch (type) {
    case "backup_progress": {
      const progress = event as BackupProgress;
      if (!progress.email) return;
      const key = liveKey(progress.email!, progress.kind ?? "mail");
      live.update((state) => ({
        ...state,
        [key]: {
          runId: progress.runId,
          email: progress.email!,
          kind: progress.kind,
          phase: progress.phase,
          current: progress.current,
          total: progress.total,
          message: progress.message,
          status: "running",
          updatedAt: Date.now()
        }
      }));
      break;
    }
    case "backup_error": {
      const error = event as BackupErrorEvent;
      const key = liveKey(error.email, error.kind ?? "mail");
      live.update((state) => ({
        ...state,
        [key]: {
          runId: error.runId,
          email: error.email,
          kind: error.kind,
          phase: "error",
          current: 0,
          total: null,
          message: error.message,
          error: error.message,
          status: "error",
          updatedAt: Date.now()
        }
      }));
      break;
    }
    case "backup_account_done": {
      const done = event as BackupAccountDoneEvent;
      // The account is finished: remove its progress rows from the active
      // block. The dashboard account table is refreshed below and shows the
      // terminal OK/error status from kind_status.
      live.update((state) => {
        const next = { ...state };
        for (const [key, value] of Object.entries(next)) {
          if (value.runId === done.runId && value.email === done.email) {
            delete next[key];
          }
        }
        return next;
      });
      void refreshAccountView(done.accountId);
      void refreshActiveRuns();
      break;
    }
    case "backup_done": {
      const done = event as BackupDoneEvent;
      live.update((state) => {
        const next = { ...state };
        for (const [key, value] of Object.entries(next)) {
          if (value.runId === done.runId) delete next[key];
        }
        return next;
      });
      void refreshAccounts();
      void refreshActiveRuns();
      if (done.status === "failed") {
        toast("Резервное копирование завершилось с ошибкой", "error");
        void desktopNotify("MailBackup-Rust", "Резервное копирование завершилось с ошибкой");
      } else if (done.status === "partial") {
        toast("Резервное копирование завершено частично", "warning");
        void desktopNotify("MailBackup-Rust", "Резервное копирование завершено частично");
      } else if (done.status === "success") {
        toast("Резервное копирование завершено", "success");
        void desktopNotify("MailBackup-Rust", "Резервное копирование завершено");
      }
      break;
    }
    case "restore_progress": {
      const progress = event as RestoreProgressEvent;
      restoreLive.update((state) => ({
        ...state,
        [progress.jobId]: { ...progress }
      }));
      break;
    }
    case "restore_done": {
      const done = event as RestoreDoneEvent;
      restoreLive.update((state) => ({
        ...state,
        [done.jobId]: {
          type: "restore_progress",
          jobId: done.jobId,
          current: done.done,
          total: done.done + done.failed,
          message: done.error,
          status: done.status
        }
      }));
      if (done.status === "success" || done.status === "partial") {
        toast("Восстановление завершено", "success", `Готово: ${done.done}, ошибок: ${done.failed}`);
      } else {
        toast("Восстановление завершилось с ошибкой", "error", done.error ?? undefined);
      }
      break;
    }
    case "verify_progress": {
      const progress = event as BackupProgress;
      verifyLive.set({
        runId: progress.runId,
        current: progress.current,
        total: progress.total ?? 0,
        message: progress.message
      });
      break;
    }
    case "verify_done": {
      const done = event as VerifyDoneEvent;
      lastVerifyReport.set(done.report);
      verifyLive.set(null);
      if (done.report.corrupt || done.report.missing) {
        toast(
          `Проверка: повреждено ${done.report.corrupt}, отсутствует ${done.report.missing}`,
          "warning"
        );
      } else {
        toast("Проверка архива завершена: проблем нет", "success");
      }
      break;
    }
    default:
      break;
  }
}

export function setTheme(value: Theme): void {
  theme.set(value);
  applyTheme(value);
}

export function currentSettings(): Settings | null {
  return get(settings);
}

async function desktopNotify(title: string, body: string): Promise<void> {
  try {
    const localizedBody = translateLegacy(body, get(locale));
    // Windows shows the toast as "Windows PowerShell" when the executable is
    // not installed (the Tauri notification plugin only assigns the app AUMID
    // for installed builds). Keep the in-app toast instead of that misleading
    // notification.
    if (get(appInfo)?.portable) {
      return;
    }
    const plugin = await import("@tauri-apps/plugin-notification");
    let granted = await plugin.isPermissionGranted();
    if (!granted) {
      granted = (await plugin.requestPermission()) === "granted";
    }
    if (granted) {
      plugin.sendNotification({ title, body: localizedBody });
    }
  } catch {
    // Browser preview or notification permission denied.
  }
}
