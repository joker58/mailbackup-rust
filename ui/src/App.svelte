<script lang="ts">
  import { onMount } from "svelte";
  import { get } from "svelte/store";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api, isTauri } from "./lib/api";
  import { applySystemLocale, isLang, LANGS, LANGUAGE_NAMES, locale, t } from "./lib/i18n";
  import { installLegacyTranslator } from "./lib/legacy-i18n";
  import {
    appInfo,
    activeRuns,
    handleServiceEvent,
    loadSettings,
    refreshAccounts,
    refreshActiveRuns,
    setTheme,
    settings,
    theme,
    toast
  } from "./lib/stores";
  import { applyTheme, watchSystemTheme } from "./lib/theme";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import ToastHost from "./lib/components/ToastHost.svelte";
  import Icon from "./lib/components/Icon.svelte";
  import Dashboard from "./lib/screens/Dashboard.svelte";
  import Accounts from "./lib/screens/Accounts.svelte";
  import Archive from "./lib/screens/Archive.svelte";
  import History from "./lib/screens/History.svelte";
  import Restore from "./lib/screens/Restore.svelte";
  import Verify from "./lib/screens/Verify.svelte";
  import Settings from "./lib/screens/Settings.svelte";

  const routes = ["dashboard", "accounts", "archive", "history", "restore", "verify", "settings"] as const;
  type Route = (typeof routes)[number];

  const titleKeys: Record<Route, string> = {
    dashboard: "dashboard.title",
    accounts: "accounts.title",
    archive: "nav.archive",
    history: "history.title",
    restore: "restore.title",
    verify: "verify.title",
    settings: "settings.title"
  };

  function parseRoute(): Route {
    const value = window.location.hash.replace(/^#\/?/, "").split("?")[0];
    return (routes as readonly string[]).includes(value) ? (value as Route) : "dashboard";
  }

  let route = $state<Route>(parseRoute());
  let ready = $state(false);
  let startupError = $state<string | null>(null);
  let locked = $state(false);
  let lockConfigured = $state(false);
  let lockPassword = $state("");
  let lockError = $state<string | null>(null);
  let unlocking = $state(false);
  let lastActivity = Date.now();

  const lockRequired = $derived(lockConfigured && ($settings?.lockEnabled ?? false));
  const lockTimeoutMs = $derived(Math.max(1, $settings?.lockTimeoutMinutes ?? 5) * 60_000);

  $effect(() => {
    if (!$settings?.lockEnabled) {
      lockConfigured = false;
      locked = false;
      return;
    }
    void api
      .appLockStatus()
      .then((enabled) => {
        lockConfigured = enabled;
        if (!enabled) locked = false;
      })
      .catch(() => {});
  });

  function touchActivity() {
    if (!locked) lastActivity = Date.now();
  }

  async function unlock() {
    if (!lockPassword || unlocking) return;
    unlocking = true;
    lockError = null;
    try {
      const ok = await api.verifyAppLock(lockPassword);
      if (ok) {
        locked = false;
        lockPassword = "";
        lastActivity = Date.now();
      } else {
        lockError = $t("lock.wrong");
      }
    } catch (cause) {
      lockError = String(cause);
    } finally {
      unlocking = false;
    }
  }

  const titleKey = $derived(titleKeys[route]);
  const archivePath = $derived($settings?.archiveDir ?? $appInfo?.archiveDir ?? "");

  $effect(() => {
    applyTheme($theme);
    return watchSystemTheme($theme);
  });

  onMount(() => {
    const onHash = () => {
      route = parseRoute();
    };
    // Keep Ctrl/Cmd+C inside the webview. Some Windows/WebView2 shell
    // integrations treat the unhandled accelerator as a host command.
    const copyGuard = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "c") {
        const target = event.target;
        const editable =
          target instanceof HTMLElement
            ? target.closest("input, textarea, [contenteditable='true']")
            : null;
        const selection = window.getSelection()?.toString() ?? "";
        // With no text selection and no editable focus, Ctrl+C has nothing to
        // copy; prevent any host-level default that could close the window.
        if (!editable && !selection) {
          event.preventDefault();
        }
        event.stopPropagation();
      }
    };
    window.addEventListener("hashchange", onHash);
    window.addEventListener("keydown", copyGuard, true);
    onHash();

    const unlisten: UnlistenFn[] = [];
    const stopLegacyTranslator = installLegacyTranslator(() => get(locale));
    const timer = setInterval(() => {
      void refreshActiveRuns().catch(() => {});
    }, 4000);
    const lockTimer = setInterval(() => {
      if (
        lockRequired &&
        !locked &&
        Date.now() - lastActivity >= lockTimeoutMs
      ) {
        locked = true;
        lockPassword = "";
        lockError = null;
      }
    }, 5000);
    window.addEventListener("mousedown", touchActivity, true);
    window.addEventListener("keydown", touchActivity, true);
    window.addEventListener("touchstart", touchActivity, true);

    void (async () => {
      try {
        if (!isTauri()) {
          startupError =
            "Этот интерфейс открыт в обычном браузере. Запустите `npm run tauri dev` или собранное приложение MailBackup-Rust.";
          return;
        }
        appInfo.set(await api.appInfo());
        const loaded = await loadSettings();
        lockConfigured = await api.appLockStatus();
        locked = lockConfigured && !!loaded?.lockEnabled;
        if (loaded && isLang(loaded.locale)) {
          locale.set(loaded.locale);
        } else {
          applySystemLocale($appInfo?.systemLocale);
        }
        await Promise.all([refreshAccounts(), refreshActiveRuns()]);
        for (const name of [
          "backup://progress",
          "backup://error",
          "backup://account-done",
          "backup://done",
          "restore://progress",
          "restore://done",
          "verify://progress",
          "verify://done",
          "app://log"
        ]) {
          unlisten.push(await listen(name, (event) => handleServiceEvent(event.payload)));
        }
      } catch (cause) {
        startupError = String(cause);
      } finally {
        ready = true;
      }
    })();

    return () => {
      window.removeEventListener("hashchange", onHash);
      window.removeEventListener("keydown", copyGuard, true);
      clearInterval(timer);
      clearInterval(lockTimer);
      window.removeEventListener("mousedown", touchActivity, true);
      window.removeEventListener("keydown", touchActivity, true);
      window.removeEventListener("touchstart", touchActivity, true);
      stopLegacyTranslator();
      for (const stop of unlisten) stop();
    };
  });

  async function persistPreference(patch: Partial<{ theme: string; locale: string }>) {
    const current = $settings;
    if (!current) return;
    try {
      const saved = await api.saveSettings({ ...current, ...patch } as typeof current);
      settings.set(saved);
    } catch (cause) {
      console.warn("preference was not persisted", cause);
    }
  }

  function toggleTheme() {
    const next = $theme === "dark" ? "light" : "dark";
    setTheme(next);
    void persistPreference({ theme: next });
  }

  function changeLocale(next: string) {
    if (!isLang(next)) return;
    locale.set(next);
    void persistPreference({ locale: next });
  }

  async function openArchive() {
    if (!archivePath) return;
    try {
      await api.openArchiveFolder();
    } catch (cause) {
      toast("Не удалось открыть папку архива", "error", String(cause));
    }
  }
</script>

{#if ready && locked}
  <div class="lock-screen">
    <div class="lock-card">
      <div class="lock-icon"><Icon name="lock" size={28} /></div>
      <h1>{$t("lock.title")}</h1>
      <p class="subtle">{$t("lock.subtitle")}</p>
      <form onsubmit={(event) => { event.preventDefault(); void unlock(); }}>
        <input
          class="input"
          type="password"
          autocomplete="current-password"
          placeholder={$t("lock.password")}
          bind:value={lockPassword}
        />
        {#if lockError}
          <div class="warning" style="margin-top:8px">{lockError}</div>
        {/if}
        <button class="btn btn-primary" type="submit" disabled={unlocking || !lockPassword}>
          {unlocking ? $t("lock.checking") : $t("lock.unlock")}
        </button>
      </form>
    </div>
  </div>
{:else if !ready}
  <div class="shell">
    <div class="main">
      <main class="content">
        <div class="empty">{$t("common.loading")}</div>
      </main>
    </div>
  </div>
{:else}
  <div class="shell">
    <Sidebar {route} />
    <div class="main">
      <header class="topbar">
        <div class="topbar-title">{$t(titleKey)}</div>
        <div class="topbar-actions">
          {#if archivePath}
            <button
              class="archive-chip"
              type="button"
              title={$t("topbar.archiveFolder").replace("{path}", archivePath)}
              onclick={openArchive}
            >
              <Icon name="folder" size={15} />
              <span class="archive-path">{archivePath}</span>
              <span class="archive-open">{$t("topbar.open")}</span>
            </button>
          {/if}
          {#if $activeRuns.length > 0}
            <span class="badge badge-running">{$activeRuns.length} {$t("status.running").toLowerCase()}</span>
          {/if}
          <button class="btn btn-ghost btn-icon" type="button" title={$t("topbar.theme")} onclick={toggleTheme}>
            <Icon name={$theme === "dark" ? "sun" : "moon"} size={17} />
          </button>
          <select
            class="select lang-select"
            title={$t("topbar.language")}
            value={$locale}
            onchange={(event) => changeLocale(event.currentTarget.value)}
          >
            {#each LANGS as lang}
              <option value={lang}>{LANGUAGE_NAMES[lang]}</option>
            {/each}
          </select>
        </div>
      </header>
      <main class="content">
        {#if startupError}
          <div class="warning" style="margin-bottom:18px;white-space:pre-wrap">
            {startupError}
          </div>
        {/if}
        {#if route === "dashboard"}
          <Dashboard />
        {:else if route === "accounts"}
          <Accounts />
        {:else if route === "archive"}
          <Archive />
        {:else if route === "history"}
          <History />
        {:else if route === "restore"}
          <Restore />
        {:else if route === "verify"}
          <Verify />
        {:else if route === "settings"}
          <Settings />
        {/if}
      </main>
    </div>
  </div>
{/if}

<ToastHost />
