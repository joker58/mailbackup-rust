import type { Theme } from "./types";

export function applyTheme(theme: Theme): void {
  if (typeof document === "undefined") return;
  const resolved =
    theme === "system"
      ? window.matchMedia("(prefers-color-scheme: dark)").matches
        ? "dark"
        : "light"
      : theme;
  document.documentElement.dataset.theme = resolved;
  document.documentElement.style.colorScheme = resolved;
}

export function watchSystemTheme(theme: Theme): () => void {
  if (typeof window === "undefined" || theme !== "system") return () => {};
  const media = window.matchMedia("(prefers-color-scheme: dark)");
  const listener = () => applyTheme("system");
  media.addEventListener("change", listener);
  return () => media.removeEventListener("change", listener);
}
