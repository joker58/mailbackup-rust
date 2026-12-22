import type { Lang } from "./i18n";
import type { DataKind, RunStatus } from "./types";

export function formatDate(value: string | null | undefined): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString(undefined, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit"
  });
}

export function formatBytes(
  bytes: number | null | undefined,
  lang: Lang = "en"
): string {
  const units =
    lang === "ru"
      ? ["Б", "КБ", "МБ", "ГБ", "ТБ"]
      : ["B", "KB", "MB", "GB", "TB"];
  if (!bytes || bytes <= 0) return `0 ${units[0]}`;
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${value.toFixed(index === 0 ? 0 : 1)} ${units[index]}`;
}

export function formatGigabytes(bytes: number | null | undefined): string {
  return `${((bytes ?? 0) / 1024 ** 3).toFixed(2)} GB`;
}

export function runStatusClass(status: RunStatus): string {
  return `badge badge-${status}`;
}

export function kindLabel(kind: DataKind, lang: Lang): string {
  const labels: Record<DataKind, Record<Lang, string>> = {
    mail: { ru: "Почта", en: "Mail", pt: "Correio", es: "Correo", de: "E-Mail" },
    files: { ru: "Файлы", en: "Files", pt: "Ficheiros", es: "Archivos", de: "Dateien" },
    contacts: { ru: "Контакты", en: "Contacts", pt: "Contactos", es: "Contactos", de: "Kontakte" },
    calendar: { ru: "Календарь", en: "Calendar", pt: "Calendário", es: "Calendario", de: "Kalender" }
  };
  return labels[kind][lang];
}

export function shortPath(value: string, max = 60): string {
  if (value.length <= max) return value;
  return `…${value.slice(value.length - max + 1)}`;
}
