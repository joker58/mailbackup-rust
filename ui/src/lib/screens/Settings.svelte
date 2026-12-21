<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { t } from "../i18n";
  import {
    accounts,
    appInfo,
    loadSettings,
    setTheme,
    settings,
    theme,
    toast
  } from "../stores";
  import type { DataKind, RetentionRule, ScheduleMode, ServiceStatus, Settings } from "../types";
  import { applyTheme } from "../theme";
  import Icon from "../components/Icon.svelte";
  import AccountSelect from "../components/AccountSelect.svelte";
  import { applySystemLocale, clearLocalePreference, isLang, LANGUAGE_NAMES, locale } from "../i18n";
  import { PROVIDERS } from "../types";

  let draft = $state<Settings | null>(null);
  let saving = $state(false);
  let smtpPassword = $state("");
  let oauthSecret = $state("");
  let oauthConfigured = $state(false);
  let builtinOAuthAvailable = $state(true);
  let s3Secret = $state("");
  let deletedDays = $state("");
  let nextRun = $state<string | null>(null);
  let taskStatus = $state<string | null>(null);
  let autostartOn = $state(false);
  let updateStatus = $state<string | null>(null);
  let pendingUpdate = $state<any>(null);
  let checkingUpdate = $state(false);
  let imapSearch = $state("");
  const LOCALE_OPTIONS = ["ru", "en", "pt", "es", "de"] as const;
  let error = $state<string | null>(null);
  let rules = $state<RetentionRule[]>([]);
  let ruleAccount = $state("");
  let ruleKind = $state("");
  let ruleFolder = $state("");
  let ruleDays = $state("");
  let ruleEnabled = $state(true);
  let lockPassword = $state("");
  let lockConfirm = $state("");
  let lockConfigured = $state(false);
  let service = $state<ServiceStatus | null>(null);
  let serviceAccount = $state("");
  let servicePassword = $state("");
  let serviceVirtual = $state(true);
  let serviceDataDir = $state("");
  let serviceArchiveDir = $state("");
  let serviceBusy = $state(false);
  let serviceAction = $state("");
  let admin = $state(true);
  let oauthFileInput = $state<HTMLInputElement | null>(null);
  let oauthImporting = $state(false);

  type SettingsTab =
    | "general"
    | "schedule"
    | "service"
    | "notifications"
    | "storage"
    | "imap"
    | "about";
  let settingsTab = $state<SettingsTab>("general");
  const usingCustomOAuth = $derived(Boolean(draft?.oauthClientId?.trim()));

  const weekdays = [
    { value: 1, label: "Пн" },
    { value: 2, label: "Вт" },
    { value: 3, label: "Ср" },
    { value: 4, label: "Чт" },
    { value: 5, label: "Пт" },
    { value: 6, label: "Сб" },
    { value: 7, label: "Вс" }
  ];

  onMount(() => {
    void init();
    const timer = setInterval(() => {
      if ($appInfo?.os === "windows" && !serviceBusy) {
        void refreshService();
      }
    }, 3000);
    return () => clearInterval(timer);
  });

  async function init() {
    try {
      if (!$appInfo) {
        appInfo.set(await api.appInfo());
      }
      const loaded = (await loadSettings()) ?? (await api.getSettings());
      draft = $state.snapshot(loaded) as Settings;
      deletedDays = loaded.retention.deletedRemoteDays?.toString() ?? "";
      if ($accounts.length === 0) {
        accounts.set(await api.listAccounts());
      }
      rules = await api.listRetentionRules();
      lockConfigured = await api.appLockStatus();
      oauthConfigured = await api.oauthClientSecretPresent();
      builtinOAuthAvailable = await api.oauthBuiltinClientAvailable();
      serviceDataDir = $appInfo?.dataDir ?? loaded.archiveDir;
      serviceArchiveDir = loaded.archiveDir;
      if ($appInfo?.os === "windows") {
        admin = await api.isElevated();
        await refreshService();
      }
      await refreshNextRun();
      try {
        const { isEnabled } = await import("@tauri-apps/plugin-autostart");
        autostartOn = await isEnabled();
      } catch {
        autostartOn = loaded.autostart;
      }
    } catch (cause) {
      error = String(cause);
    }
  }

  async function refreshService() {
    try {
      service = await api.serviceStatus();
      if (service.account) serviceAccount = service.account;
    } catch (cause) {
      service = {
        installed: false,
        running: false,
        state: "NOT_INSTALLED",
        account: null,
        binaryPath: null,
        error: String(cause)
      };
    }
  }

  async function installService() {
    if (!serviceVirtual && (!serviceAccount.trim() || !servicePassword)) {
      toast($t("settings.serviceCredentialsRequired"), "error");
      return;
    }
    serviceBusy = true;
    serviceAction = "install";
    try {
      const result = await api.serviceInstall(
        serviceAccount,
        servicePassword,
        serviceDataDir,
        serviceArchiveDir,
        serviceVirtual
      );
      service = result.status;
      servicePassword = "";
      toast(result.message, "success");
    } catch (cause) {
      toast($t("settings.serviceInstallFailed"), "error", String(cause));
    } finally {
      serviceBusy = false;
      serviceAction = "";
    }
  }

  async function controlService(action: "start" | "stop" | "restart") {
    serviceBusy = true;
    serviceAction = action;
    try {
      const result = await api.serviceControl(action);
      service = result.status;
      toast(result.message, "success");
    } catch (cause) {
      toast($t("settings.serviceControlFailed"), "error", String(cause));
    } finally {
      serviceBusy = false;
      serviceAction = "";
    }
  }

  async function uninstallService() {
    if (!confirm($t("settings.serviceUninstallConfirm"))) return;
    serviceBusy = true;
    serviceAction = "uninstall";
    try {
      const result = await api.serviceUninstall();
      service = result.status;
      toast(result.message, "success");
    } catch (cause) {
      toast($t("settings.serviceControlFailed"), "error", String(cause));
    } finally {
      serviceBusy = false;
      serviceAction = "";
    }
  }

  async function restartAsAdmin() {
    try {
      await api.restartElevated();
    } catch (cause) {
      toast($t("settings.serviceControlFailed"), "error", String(cause));
    }
  }

  async function refreshNextRun() {
    try {
      nextRun = await api.nextScheduledRun();
    } catch {
      nextRun = null;
    }
  }

  function toggleWeekday(day: number) {
    if (!draft) return;
    const set = new Set(draft.schedule.weekdays);
    if (set.has(day)) set.delete(day);
    else set.add(day);
    draft.schedule.weekdays = [...set].sort((a, b) => a - b);
  }

  function onThemeChange() {
    if (draft) {
      theme.set(draft.theme);
      applyTheme(draft.theme);
    }
  }

  function onLocaleChange() {
    if (!draft) return;
    if (isLang(draft.locale)) {
      locale.set(draft.locale);
    } else {
      applySystemLocale($appInfo?.systemLocale, true);
      clearLocalePreference();
    }
  }

  async function saveRetentionRule() {
    try {
      const rule: RetentionRule = {
        id: 0,
        accountId: ruleAccount ? Number(ruleAccount) : null,
        kind: ruleKind ? (ruleKind as DataKind) : null,
        folder: ruleFolder.trim() || null,
        deletedRemoteDays:
          String(ruleDays).trim() === "" ? null : Math.max(1, Number(ruleDays)),
        enabled: ruleEnabled
      };
      await api.saveRetentionRule(rule);
      rules = await api.listRetentionRules();
      ruleFolder = "";
      ruleDays = "";
      toast("Правило retention сохранено", "success");
    } catch (cause) {
      toast("Не удалось сохранить правило retention", "error", String(cause));
    }
  }

  async function removeRetentionRule(id: number) {
    try {
      await api.deleteRetentionRule(id);
      rules = await api.listRetentionRules();
    } catch (cause) {
      toast("Не удалось удалить правило retention", "error", String(cause));
    }
  }

  async function save() {
    if (!draft) return;
    const previousSchedule = JSON.stringify($settings?.schedule ?? null);
    saving = true;
    error = null;
    try {
      if (draft.lockEnabled && !lockConfigured && !lockPassword.trim()) {
        throw new Error("Для включения защиты задайте пароль");
      }
      if (lockPassword.trim() && lockPassword !== lockConfirm) {
        throw new Error("Пароли не совпадают");
      }
      draft.retention.deletedRemoteDays =
        String(deletedDays).trim() === "" ? null : Math.max(1, Number(deletedDays));
      const wantLock = draft.lockEnabled;
      const wantTimeout = draft.lockTimeoutMinutes;
      const payload = { ...$state.snapshot(draft), lockEnabled: false } as Settings;
      const saved = await api.saveSettings(payload);
      settings.set(saved);
      draft = $state.snapshot(saved) as Settings;
      const locked = await api.configureAppLock(
        wantLock,
        wantTimeout,
        lockPassword.trim() || null
      );
      settings.set(locked);
      draft = $state.snapshot(locked) as Settings;
      lockConfigured = locked.lockEnabled;
      lockPassword = "";
      lockConfirm = "";
      setTheme(saved.theme);
      if (isLang(saved.locale)) locale.set(saved.locale);
      else {
        applySystemLocale($appInfo?.systemLocale, true);
        clearLocalePreference();
      }
      if (saved.autostart !== autostartOn) {
        try {
          const plugin = await import("@tauri-apps/plugin-autostart");
          if (saved.autostart) await plugin.enable();
          else await plugin.disable();
          autostartOn = saved.autostart;
        } catch (cause) {
          toast("Не удалось изменить автозапуск", "warning", String(cause));
        }
      }
      await refreshNextRun();
      if (previousSchedule !== JSON.stringify(saved.schedule)) {
        const current = await api.serviceStatus();
        if (current.running) {
          await controlService("restart");
        }
      }
      toast($t("settings.saved"), "success");
    } catch (cause) {
      error = String(cause);
      toast("Не удалось сохранить настройки", "error", String(cause));
    } finally {
      saving = false;
    }
  }

  async function saveS3Password() {
    try {
      await api.setS3Password(s3Secret.trim() || null);
      s3Secret = "";
      toast("Секретный ключ S3 сохранён", "success");
    } catch (cause) {
      toast("Не удалось сохранить ключ S3", "error", String(cause));
    }
  }

  async function syncS3() {
    try {
      const result = await api.s3Sync();
      toast(
        result ? `S3: загружено файлов ${result[0]}, байт ${result[1]}` : "S3 выключен",
        "success"
      );
    } catch (cause) {
      toast("Не удалось синхронизировать S3", "error", String(cause));
    }
  }

  async function saveSmtpPassword() {    try {
      await api.setSmtpPassword(smtpPassword.trim() || null);
      smtpPassword = "";
      toast("Пароль SMTP сохранён в защищённом хранилище", "success");
    } catch (cause) {
      toast("Не удалось сохранить пароль SMTP", "error", String(cause));
    }
  }

  async function saveOAuthSecret() {
    if (!oauthSecret.trim()) return;
    try {
      await api.setOAuthClientSecret(oauthSecret.trim());
      oauthConfigured = await api.oauthClientSecretPresent();
      oauthSecret = "";
      toast($t("settings.oauthSaved"), "success");
    } catch (cause) {
      toast($t("settings.oauthSecretFailed"), "error", String(cause));
    }
  }

  function pickOAuthJson() {
    oauthFileInput?.click();
  }

  async function onOAuthJson(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    oauthImporting = true;
    try {
      const imported = await api.importOAuthClientJson(await file.text());
      settings.set(imported);
      if (draft) draft.oauthClientId = imported.oauthClientId;
      oauthConfigured = await api.oauthClientSecretPresent();
      oauthSecret = "";
      toast($t("settings.oauthImportSuccess"), "success");
    } catch (cause) {
      toast($t("settings.oauthImportFailed"), "error", String(cause));
    } finally {
      oauthImporting = false;
      input.value = "";
    }
  }

  async function resetOAuthClient() {
    if (!confirm($t("settings.oauthResetWarning"))) return;
    try {
      const reset = await api.resetOAuthClient();
      settings.set(reset);
      if (draft) draft.oauthClientId = reset.oauthClientId;
      oauthConfigured = await api.oauthClientSecretPresent();
      oauthSecret = "";
      toast($t("settings.oauthResetDone"), "success");
    } catch (cause) {
      toast($t("settings.oauthResetFailed"), "error", String(cause));
    }
  }

  async function installTask() {
    if (!draft) return;
    if (draft.schedule.runWhenLoggedOut) {
      const confirmed = confirm(
        "Режим «без входа пользователя» требует прав администратора. Продолжить?"
      );
      if (!confirmed) return;
    }
    try {
      await save();
      taskStatus = await api.installOsSchedule();
      toast(taskStatus, "success");
    } catch (cause) {
      taskStatus = String(cause);
      toast("Не удалось установить системное задание", "error", String(cause));
    }
  }

  async function removeTask() {
    try {
      taskStatus = await api.removeOsSchedule();
      toast(taskStatus, "info");
    } catch (cause) {
      toast("Не удалось удалить задание", "error", String(cause));
    }
  }

  async function showTaskStatus() {
    try {
      taskStatus = await api.osScheduleStatus();
    } catch (cause) {
      taskStatus = String(cause);
    }
  }

  async function checkUpdates() {
    checkingUpdate = true;
    updateStatus = $t("settings.checkingUpdates");
    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      const update = await check();
      if (update) {
        pendingUpdate = update;
        updateStatus = $t("settings.updateAvailable").replace("{version}", update.version);
        toast(updateStatus, "info");
      } else {
        pendingUpdate = null;
        updateStatus = $t("settings.updateNone");
        toast(updateStatus, "success");
      }
    } catch (cause) {
      const text = String(cause);
      // The updater plugin needs a signed latest.json. If that manifest is
      // missing or malformed, fall back to the public GitHub release API so the
      // button still reports a useful result instead of a raw plugin error.
      let fallbackChecked = false;
      try {
        const response = await fetch(
          "https://api.github.com/repos/joker58/mailbackup-rust/releases/latest",
          { headers: { Accept: "application/vnd.github+json" } }
        );
        if (response.ok) {
          const latest = (await response.json()) as { tag_name?: string };
          const tag = (latest.tag_name ?? "").replace(/^v/, "");
          const current = $appInfo?.version ?? "0.1.0";
          updateStatus =
            tag && tag !== current
              ? $t("settings.updatePublished")
                  .replace("{tag}", tag)
                  .replace("{current}", current)
              : $t("settings.updateUpToDate").replace("{tag}", tag || current);
          pendingUpdate = null;
          fallbackChecked = true;
        } else {
          updateStatus = $t("settings.updateNoReleaseInfo");
        }
      } catch {
        updateStatus = $t("settings.updateNetwork");
      }
      if (fallbackChecked) {
        toast(updateStatus ?? "", "success");
      } else {
        toast($t("settings.updateFailed"), "error", text);
      }
    } finally {
      checkingUpdate = false;
    }
  }

  async function installUpdate() {
    if (!pendingUpdate) return;
    try {
      updateStatus = $t("settings.updateDownloading");
      await pendingUpdate.downloadAndInstall();
      updateStatus = $t("settings.updateInstalled");
      toast(updateStatus, "success");
    } catch (cause) {
      updateStatus = String(cause);
      toast($t("settings.updateInstallFailed"), "error", String(cause));
    }
  }

  const filteredProviders = $derived(
    PROVIDERS.filter((provider) => {
      const needle = imapSearch.trim().toLowerCase();
      if (!needle) return true;
      return (
        provider.name.toLowerCase().includes(needle) ||
        provider.imapHost.toLowerCase().includes(needle) ||
        provider.region.toLowerCase().includes(needle)
      );
    })
  );

  function modeLabel(mode: ScheduleMode): string {
    switch (mode) {
      case "daily":
        return $t("settings.daily");
      case "weekly":
        return $t("settings.weekly");
      case "monthly":
        return $t("settings.monthly");
      case "everyhours":
        return $t("settings.hours");
    }
  }
</script>

<div class="page-head">
  <div>
    <h1 class="page-title">{$t("settings.title")}</h1>
    <p class="page-subtitle">{$t("settings.subtitle")}</p>
  </div>
  <div class="page-actions">
    <button class="btn btn-primary" type="button" onclick={save} disabled={saving || !draft}>
      <Icon name="check" size={15} /> {$t("settings.save")}
    </button>
  </div>
</div>

{#if error}
  <div class="warning" style="margin-bottom:16px">{error}</div>
{/if}

{#if !draft}
  <div class="empty">{$t("common.loading")}</div>
{:else}
  <div class="tabs settings-tabs">
    <button
      type="button"
      class={settingsTab === "general" ? "active" : ""}
      onclick={() => (settingsTab = "general")}
    >
      {$t("settings.tabGeneral")}
    </button>
    <button
      type="button"
      class={settingsTab === "schedule" ? "active" : ""}
      onclick={() => (settingsTab = "schedule")}
    >
      {$t("settings.tabSchedule")}
    </button>
    {#if $appInfo?.os === "windows"}
      <button
        type="button"
        class={settingsTab === "service" ? "active" : ""}
        onclick={() => (settingsTab = "service")}
      >
        {$t("settings.tabService")}
      </button>
    {/if}
    <button
      type="button"
      class={settingsTab === "notifications" ? "active" : ""}
      onclick={() => (settingsTab = "notifications")}
    >
      {$t("settings.tabNotifications")}
    </button>
    <button
      type="button"
      class={settingsTab === "storage" ? "active" : ""}
      onclick={() => (settingsTab = "storage")}
    >
      {$t("settings.tabStorage")}
    </button>
    <button
      type="button"
      class={settingsTab === "imap" ? "active" : ""}
      onclick={() => (settingsTab = "imap")}
    >
      {$t("settings.tabImap")}
    </button>
    <button
      type="button"
      class={settingsTab === "about" ? "active" : ""}
      onclick={() => (settingsTab = "about")}
    >
      {$t("settings.tabAbout")}
    </button>
  </div>

  <div class="grid grid-2">
    {#if settingsTab === "general"}
    <section class="card">
      <h2 class="card-title">{$t("settings.archive")}</h2>
      <div class="field">
        <label for="archive-dir">{$t("settings.archive")}</label>
        <input id="archive-dir" class="input" bind:value={draft.archiveDir} />
        <div class="hint">
          {$t("settings.archiveHintOpen")}<br />
          {$t("settings.archiveHintMeta").replace("{path}", $appInfo?.dataDir ?? "—")}<br />
          {$t("settings.archiveHintNetwork")}<br />
          {$t("settings.archiveHintMove")}
        </div>
      </div>
      <div class="field-row">
        <div class="field">
          <label for="parallel">{$t("settings.parallel")}</label>
          <input id="parallel" class="input" type="number" min="1" max="4" bind:value={draft.maxParallelAccounts} />
        </div>
        <div class="field">
          <label for="theme">{$t("settings.theme")}</label>
          <select id="theme" class="select" bind:value={draft.theme} onchange={onThemeChange}>
            <option value="system">Системная</option>
            <option value="light">Светлая</option>
            <option value="dark">Тёмная</option>
          </select>
        </div>
      </div>
      <div class="field-row">
        <div class="field">
          <label for="locale">{$t("settings.locale")}</label>
          <select id="locale" class="select" bind:value={draft.locale} onchange={onLocaleChange}>
            <option value="system">{$t("settings.localeSystem")}</option>
            {#each LOCALE_OPTIONS as lang}
              <option value={lang}>{LANGUAGE_NAMES[lang]}</option>
            {/each}
          </select>
          <label class="check" style="margin-top:8px">
            <input
              type="checkbox"
              checked={draft.locale === "system"}
              onchange={(event) => {
                if (!draft) return;
                draft.locale = event.currentTarget.checked ? "system" : $locale;
                onLocaleChange();
              }}
            />
            <span>{$t("settings.localeSystemCheck")}</span>
          </label>
        </div>
        <div class="field">
          <label for="secrets-backend">{$t("settings.secrets")}</label>
          <select id="secrets-backend" class="select" bind:value={draft.secretsBackend}>
            <option value="auto">{$t("settings.secretsAuto")}</option>
            <option value="os_keyring">{$t("settings.secretsKeyring")}</option>
            <option value="encrypted_file">{$t("settings.secretsFile")}</option>
          </select>
          <div class="hint">Смена хранилища применяется при следующем запуске.</div>
        </div>
      </div>
      <label class="check" style="margin-top:8px">
        <input type="checkbox" bind:checked={draft.autostart} />
        <span>{$t("settings.autostart")}</span>
      </label>
    </section>

    <section class="card">
      <h2 class="card-title">{$t("settings.security")}</h2>
      <label class="check" style="margin-bottom:12px">
        <input type="checkbox" bind:checked={draft.lockEnabled} />
        <span>{$t("settings.lockEnabled")}</span>
      </label>
      <div class="field">
        <label for="lock-timeout">{$t("settings.lockTimeout")}</label>
        <input
          id="lock-timeout"
          class="input"
          type="number"
          min="1"
          max="240"
          bind:value={draft.lockTimeoutMinutes}
        />
        <div class="hint">{$t("settings.lockTimeoutHint")}</div>
      </div>
      <div class="field">
        <label for="lock-password">
          {lockConfigured ? $t("settings.lockNewPassword") : $t("settings.lockPassword")}
        </label>
        <input
          id="lock-password"
          class="input"
          type="password"
          autocomplete="new-password"
          bind:value={lockPassword}
        />
      </div>
      <div class="field">
        <label for="lock-confirm">{$t("settings.lockConfirm")}</label>
        <input
          id="lock-confirm"
          class="input"
          type="password"
          autocomplete="new-password"
          bind:value={lockConfirm}
        />
      </div>
      <div class="hint">{$t("settings.lockHint")}</div>
    </section>

    {:else if settingsTab === "schedule"}
    <div style="grid-column:1/-1">
    <section class="card">
      <h2 class="card-title">
        <span>{$t("settings.schedule")}</span>
        {#if nextRun}
          <span class="sub">{$t("settings.nextRun")}: {new Date(nextRun).toLocaleString()}</span>
        {/if}
      </h2>
      <div class="next-run-box">
        <div class="hint">{$t("settings.nextRun")}</div>
        <div class="next-run-time">
          {nextRun ? new Date(nextRun).toLocaleString() : $t("settings.nextRunOff")}
        </div>
        <div class="hint">
          {draft.schedule.enabled
            ? service?.running
              ? $t("settings.nextRunByService")
              : $t("settings.nextRunByApp")
            : $t("settings.nextRunOffHint")}
        </div>
      </div>
      <label class="check" style="margin-bottom:12px">
        <input type="checkbox" bind:checked={draft.schedule.enabled} />
        <span>{$t("settings.scheduleEnabled")}</span>
      </label>
      <div class="field-row">
        <div class="field">
          <label for="schedule-mode">{$t("settings.mode")}</label>
          <select id="schedule-mode" class="select" bind:value={draft.schedule.mode}>
            <option value="daily">{modeLabel("daily")}</option>
            <option value="weekly">{modeLabel("weekly")}</option>
            <option value="monthly">{modeLabel("monthly")}</option>
            <option value="everyhours">{modeLabel("everyhours")}</option>
          </select>
        </div>
        {#if draft.schedule.mode !== "everyhours"}
          <div class="field">
            <label for="schedule-time">{$t("settings.time")}</label>
            <input id="schedule-time" class="input" type="time" bind:value={draft.schedule.time} />
          </div>
        {:else}
          <div class="field">
            <label for="schedule-hours">{$t("settings.interval")}</label>
            <input id="schedule-hours" class="input" type="number" min="1" max="168" bind:value={draft.schedule.everyHours} />
          </div>
        {/if}
      </div>
      {#if draft.schedule.mode === "weekly"}
        <div class="field">
          <div class="field-label">{$t("settings.weekdays")}</div>
          <div class="toolbar">
            {#each weekdays as day}
              <label class="check">
                <input
                  type="checkbox"
                  checked={draft.schedule.weekdays.includes(day.value)}
                  onchange={() => toggleWeekday(day.value)}
                />
                <span>{day.label}</span>
              </label>
            {/each}
          </div>
        </div>
      {/if}
      {#if draft.schedule.mode === "monthly"}
        <div class="field">
          <label for="schedule-day">{$t("settings.day")}</label>
          <input id="schedule-day" class="input" type="number" min="1" max="31" bind:value={draft.schedule.dayOfMonth} />
        </div>
      {/if}
      <label class="check" style="margin:10px 0">
        <input type="checkbox" bind:checked={draft.schedule.runWhenLoggedOut} />
        <span>{$t("settings.loggedOut")}</span>
      </label>
      <div class="toolbar">
        <button class="btn" type="button" onclick={installTask}>{$t("settings.installTask")}</button>
        <button class="btn" type="button" onclick={removeTask}>{$t("settings.removeTask")}</button>
        <button class="btn btn-ghost" type="button" onclick={showTaskStatus}>{$t("settings.taskStatus")}</button>
      </div>
      {#if taskStatus}
        <pre class="mono" style="white-space:pre-wrap;margin-top:10px;max-height:160px;overflow:auto">{taskStatus}</pre>
      {/if}
      <div class="hint" style="margin-top:8px">
        {$t("settings.taskHint")}<br />
        {$t("settings.taskHintAdmin")}
      </div>
    </section>
    </div>

    {:else if settingsTab === "service"}
    {#if $appInfo?.os === "windows"}
      <section class="card" style="grid-column:1/-1">
        <h2 class="card-title">
          <span>{$t("settings.serviceTitle")}</span>
          {#if service}
            <span class="badge {service.running ? "badge-success" : service.installed ? "badge-partial" : "badge-failed"}">
              {service.running
                ? $t("settings.serviceRunning")
                : service.installed
                  ? $t("settings.serviceStopped")
                  : $t("settings.serviceNotInstalled")}
            </span>
          {/if}
        </h2>
        <div class="hint" style="margin-bottom:12px">
          {$t("settings.serviceHint")}
        </div>
        {#if !admin}
          <div class="warning" style="margin-bottom:12px">
            <div>{$t("settings.serviceAdminRequired")}</div>
            <button class="btn" type="button" onclick={restartAsAdmin} style="margin-top:8px">
              {$t("settings.serviceRunAsAdmin")}
            </button>
          </div>
        {/if}
        <label class="check" style="margin-bottom:12px">
          <input type="checkbox" bind:checked={serviceVirtual} />
          <span>{$t("settings.serviceVirtual")}</span>
        </label>
        {#if serviceVirtual}
          <div class="hint" style="margin-bottom:12px">{$t("settings.serviceVirtualHint")}</div>
        {:else}
          <div class="field-row">
            <div class="field">
              <label for="service-account">{$t("settings.serviceAccount")}</label>
              <input id="service-account" class="input" bind:value={serviceAccount} placeholder=".\MailBackupSvc" />
            </div>
            <div class="field">
              <label for="service-password">{$t("settings.servicePassword")}</label>
              <input
                id="service-password"
                class="input"
                type="password"
                autocomplete="new-password"
                bind:value={servicePassword}
              />
            </div>
          </div>
        {/if}
        <div class="field-row">
          <div class="field">
            <label for="service-data">{$t("settings.serviceDataDir")}</label>
            <input id="service-data" class="input" bind:value={serviceDataDir} readonly />
          </div>
          <div class="field">
            <label for="service-archive">{$t("settings.serviceArchiveDir")}</label>
            <input id="service-archive" class="input" bind:value={serviceArchiveDir} readonly />
          </div>
        </div>
        <div class="hint" style="margin-top:6px">{$t("settings.servicePathsHint")}</div>
        <div class="toolbar" style="margin-top:12px">
          <button class="btn btn-primary" type="button" onclick={installService} disabled={serviceBusy}>
            {#if serviceBusy && serviceAction === "install"}
              <span class="spinner" aria-hidden="true"></span>
              {service?.installed ? $t("settings.serviceUpdating") : $t("settings.serviceInstalling")}
            {:else}
              {service?.installed ? $t("settings.serviceUpdate") : $t("settings.serviceInstall")}
            {/if}
          </button>
          {#if service?.installed}
            <button class="btn" type="button" onclick={() => controlService(service?.running ? "stop" : "start")} disabled={serviceBusy}>
              {serviceBusy && (serviceAction === "start" || serviceAction === "stop")
                ? serviceAction === "start"
                  ? $t("settings.serviceStarting")
                  : $t("settings.serviceStopping")
                : service.running
                  ? $t("settings.serviceStop")
                  : $t("settings.serviceStart")}
            </button>
            <button class="btn" type="button" onclick={() => controlService("restart")} disabled={serviceBusy}>
              {serviceBusy && serviceAction === "restart" ? $t("settings.serviceRestarting") : $t("settings.serviceRestart")}
            </button>
            <button class="btn btn-danger" type="button" onclick={uninstallService} disabled={serviceBusy}>
              {serviceBusy && serviceAction === "uninstall" ? $t("settings.serviceUninstalling") : $t("settings.serviceUninstall")}
            </button>
          {/if}
        </div>
        {#if service?.account}
          <div class="hint" style="margin-top:8px">
            {$t("settings.serviceRunsAs").replace("{account}", service.account)}
          </div>
        {/if}
        {#if service?.error && !service.installed}
          <div class="hint" style="margin-top:6px">{$t("settings.serviceNotInstalled")}</div>
        {/if}
      </section>
    {/if}

    {:else if settingsTab === "notifications"}
    <div style="grid-column:1/-1;display:grid;gap:16px">
    <section class="card">
      <h2 class="card-title">{$t("settings.oauth")}</h2>
      {#if usingCustomOAuth}
        <div class="toolbar" style="margin-bottom:10px">
          <span class="badge badge-partial">{$t("settings.oauthCustomActive")}</span>
        </div>
      {:else if builtinOAuthAvailable}
        <div class="hint" style="margin-bottom:10px">{$t("settings.oauthBuiltin")}</div>
      {:else}
        <div class="warning" style="margin-bottom:10px">
          {$t("settings.oauthBuiltinUnavailable")}
        </div>
      {/if}
      <details class="oauth-advanced" open={usingCustomOAuth}>
        <summary>{$t("settings.oauthCustom")}</summary>
        <div class="toolbar" style="margin-bottom:12px">
          <button
            class="btn"
            type="button"
            onclick={pickOAuthJson}
            disabled={oauthImporting || saving}
          >
            {oauthImporting ? $t("settings.oauthImporting") : $t("settings.oauthImportJson")}
          </button>
          <input
            type="file"
            accept=".json,application/json"
            bind:this={oauthFileInput}
            onchange={onOAuthJson}
            style="display:none"
          />
        </div>
        <div class="field">
          <label for="oauth-client-id">{$t("settings.oauthClientId")}</label>
          <input
            id="oauth-client-id"
            class="input"
            bind:value={draft.oauthClientId}
            placeholder="1234567890-abc.apps.googleusercontent.com"
          />
        </div>
        <div class="secret-row">
          <div class="field">
            <label for="oauth-client-secret">{$t("settings.oauthClientSecret")}</label>
            <input
              id="oauth-client-secret"
              class="input"
              type="password"
              bind:value={oauthSecret}
              autocomplete="new-password"
              placeholder={oauthConfigured
                ? $t("settings.oauthSecretPlaceholderSaved")
                : $t("settings.oauthSecretPlaceholder")}
            />
          </div>
          <button
            class="btn"
            type="button"
            onclick={saveOAuthSecret}
            disabled={!oauthSecret.trim()}
          >
            {$t("settings.oauthSaveSecret")}
          </button>
        </div>
        <div class="toolbar" style="margin-top:8px">
          <span class="badge {oauthConfigured ? "badge-success" : "badge-partial"}">
            {oauthConfigured ? $t("settings.oauthSecretSaved") : $t("settings.oauthSecretMissing")}
          </span>
          <span class="hint">
            {oauthConfigured ? $t("settings.oauthConfigured") : $t("settings.oauthNotConfigured")}
          </span>
        </div>
        <div class="hint" style="margin-top:6px">{$t("settings.oauthHint")}</div>
        {#if usingCustomOAuth}
          <div class="toolbar" style="margin-top:12px">
            <button
              class="btn btn-danger"
              type="button"
              onclick={resetOAuthClient}
              disabled={saving || oauthImporting}
            >
              {$t("settings.oauthReset")}
            </button>
          </div>
        {/if}
      </details>
    </section>

    <section class="card">
      <h2 class="card-title">{$t("settings.smtp")}</h2>
      <label class="check" style="margin-bottom:12px">
        <input type="checkbox" bind:checked={draft.smtp.enabled} />
        <span>{$t("settings.smtpEnabled")}</span>
      </label>
      <div class="field-row">
        <div class="field">
          <label for="smtp-host">{$t("settings.smtpHost")}</label>
          <input id="smtp-host" class="input" bind:value={draft.smtp.host} placeholder="smtp.yandex.ru" />
        </div>
        <div class="field">
          <label for="smtp-port">{$t("settings.smtpPort")}</label>
          <input id="smtp-port" class="input" type="number" bind:value={draft.smtp.port} />
        </div>
      </div>
      <div class="field-row">
        <div class="field">
          <label for="smtp-tls">{$t("settings.smtpTls")}</label>
          <select id="smtp-tls" class="select" bind:value={draft.smtp.tls}>
            <option value="starttls">STARTTLS (587)</option>
            <option value="implicit">SSL/TLS (465)</option>
            <option value="none">Без шифрования</option>
          </select>
        </div>
        <div class="field">
          <label for="smtp-user">{$t("settings.smtpUser")}</label>
          <input id="smtp-user" class="input" bind:value={draft.smtp.username} />
        </div>
      </div>
      <div class="field-row">
        <div class="field">
          <label for="smtp-from">{$t("settings.smtpFrom")}</label>
          <input id="smtp-from" class="input" bind:value={draft.smtp.from} placeholder="backup@example.org" />
        </div>
        <div class="field">
          <label for="smtp-to">{$t("settings.smtpTo")}</label>
          <input id="smtp-to" class="input" bind:value={draft.smtp.to} placeholder="admin@example.org" />
        </div>
      </div>
      <div class="field">
        <label for="smtp-notify">{$t("settings.notify")}</label>
        <select id="smtp-notify" class="select" bind:value={draft.smtp.notify}>
          <option value="errors">{$t("settings.notifyErrors")}</option>
          <option value="always">{$t("settings.notifyAlways")}</option>
          <option value="never">{$t("settings.notifyNever")}</option>
        </select>
      </div>
      <div class="secret-row">
        <div class="field">
          <label for="smtp-password">{$t("settings.smtpPassword")}</label>
          <input id="smtp-password" class="input" type="password" bind:value={smtpPassword} autocomplete="new-password" />
        </div>
        <button class="btn" type="button" onclick={saveSmtpPassword}>Сохранить пароль</button>
      </div>
    </section>
    </div>

    {:else if settingsTab === "storage"}
    <div style="grid-column:1/-1;display:grid;gap:16px">
    <section class="card">
      <h2 class="card-title">S3-хранилище (зеркало архива)</h2>
      <label class="check">
        <input type="checkbox" bind:checked={draft.s3.enabled} />
        <span>Загружать архив в S3-совместимое хранилище после бэкапа</span>
      </label>
      <div class="field-row">
        <div class="field">
          <label for="s3-endpoint">Endpoint</label>
          <input id="s3-endpoint" class="input" bind:value={draft.s3.endpoint} placeholder="https://s3.example.com" />
        </div>
        <div class="field">
          <label for="s3-region">Регион</label>
          <input id="s3-region" class="input" bind:value={draft.s3.region} placeholder="us-east-1" />
        </div>
        <div class="field">
          <label for="s3-bucket">Bucket</label>
          <input id="s3-bucket" class="input" bind:value={draft.s3.bucket} />
        </div>
      </div>
      <div class="field-row">
        <div class="field">
          <label for="s3-prefix">Prefix</label>
          <input id="s3-prefix" class="input" bind:value={draft.s3.prefix} placeholder="mailbackup" />
        </div>
        <div class="field">
          <label for="s3-access">Access key</label>
          <input id="s3-access" class="input" bind:value={draft.s3.accessKey} autocomplete="off" />
        </div>
        <div class="field">
          <label for="s3-secret">Secret key</label>
          <input id="s3-secret" class="input" type="password" bind:value={s3Secret} autocomplete="new-password" />
        </div>
      </div>
      <label class="check">
        <input type="checkbox" bind:checked={draft.s3.pathStyle} />
        <span>Path-style запросы (MinIO/Ceph)</span>
      </label>
      <div class="toolbar" style="margin-top:8px">
        <button class="btn" type="button" onclick={saveS3Password}>Сохранить secret key</button>
        <button class="btn" type="button" onclick={syncS3}>Синхронизировать сейчас</button>
      </div>
      <div class="hint" style="margin-top:8px">
        {$t("settings.s3Hint")}
      </div>
    </section>

    <section class="card">
      <h2 class="card-title">{$t("settings.retention")}</h2>
      <div class="field">
        <label for="deleted-days">{$t("settings.deletedDays")}</label>
        <input id="deleted-days" class="input" type="number" min="1" bind:value={deletedDays} placeholder="никогда" />
      </div>
      <div class="field-row">
        <div class="field">
          <label for="keep-versions">{$t("settings.versions")}</label>
          <input id="keep-versions" class="input" type="number" min="0" max="100" bind:value={draft.retention.keepFileVersions} />
        </div>
        <div class="field">
          <label for="keep-snapshots">{$t("settings.snapshots")}</label>
          <input id="keep-snapshots" class="input" type="number" min="1" max="100" bind:value={draft.retention.keepSnapshots} />
        </div>
      </div>
      <label class="check">
        <input type="checkbox" bind:checked={draft.verifyFiles} />
        <span>{$t("settings.verifyFiles")}</span>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={draft.compressArchive} />
        <span>Сжимать новые файлы архива (gzip, прозрачное чтение)</span>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={draft.encryptArchive} />
        <span>Шифровать новые файлы архива (ключ в системном хранилище)</span>
      </label>
      <div class="hint" style="margin-top:4px">
        Шифруются только новые файлы. Ключ хранится в системном хранилище: потеря ключа означает потерю зашифрованных файлов.
      </div>
      <div class="hint" style="margin-top:8px">
        По умолчанию удалённые на сервере письма и файлы остаются в архиве навсегда.
      </div>
      <h3 class="card-title" style="margin-top:18px">Правила по ящику/папке</h3>
      <div class="field-row">
        <div class="field">
          <label for="rule-account">Ящик</label>
          <AccountSelect
            accounts={$accounts}
            value={ruleAccount ? Number(ruleAccount) : null}
            allowAll
            onchange={(id) => (ruleAccount = id === null ? "" : String(id))}
          />
        </div>
        <div class="field">
          <label for="rule-kind">Тип</label>
          <select id="rule-kind" class="select" bind:value={ruleKind}>
            <option value="">Все типы</option>
            <option value="mail">Почта</option>
            <option value="files">Файлы</option>
            <option value="contacts">Контакты</option>
            <option value="calendar">Календарь</option>
          </select>
        </div>
        <div class="field">
          <label for="rule-folder">Папка</label>
          <input id="rule-folder" class="input" bind:value={ruleFolder} placeholder="Все папки" />
        </div>
        <div class="field">
          <label for="rule-days">Удалять через, дней</label>
          <input id="rule-days" class="input" type="number" min="1" bind:value={ruleDays} placeholder="никогда" />
        </div>
      </div>
      <div class="toolbar" style="margin-top:8px">
        <label class="check">
          <input type="checkbox" bind:checked={ruleEnabled} />
          <span>Правило включено</span>
        </label>
        <button class="btn" type="button" onclick={saveRetentionRule}>Добавить правило</button>
      </div>
      {#if rules.length > 0}
        <div class="table-wrap" style="margin-top:12px">
          <table class="table">
            <thead><tr><th>Ящик</th><th>Тип</th><th>Папка</th><th>Дней</th><th>Вкл.</th><th></th></tr></thead>
            <tbody>
              {#each rules as rule}
                <tr>
                  <td>{rule.accountId ?? "все"}</td>
                  <td>{rule.kind ?? "все"}</td>
                  <td>{rule.folder ?? "все"}</td>
                  <td>{rule.deletedRemoteDays ?? "никогда"}</td>
                  <td>{rule.enabled ? "да" : "нет"}</td>
                  <td><button class="btn btn-ghost" type="button" onclick={() => removeRetentionRule(rule.id)}>Удалить</button></td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
    </div>

    {:else if settingsTab === "imap"}
    <div style="grid-column:1/-1">
    <section class="card">
      <h2 class="card-title">{$t("settings.imapDirectory")}</h2>
      <div class="hint" style="margin-bottom:10px">{$t("settings.imapDirectoryHint")}</div>
      <input class="input" bind:value={imapSearch} placeholder={$t("settings.imapSearch")} />
      <div class="table-wrap" style="margin-top:10px;max-height:420px;overflow:auto">
        <table class="table">
          <thead>
            <tr>
              <th>{$t("common.provider")}</th>
              <th>{$t("settings.imapServer")}</th>
              <th>{$t("settings.smtpPort")}</th>
              <th>{$t("settings.imapSecurity")}</th>
              <th>{$t("settings.imapAuth")}</th>
            </tr>
          </thead>
          <tbody>
            {#each filteredProviders as provider}
              <tr>
                <td>{provider.name}</td>
                <td class="mono">{provider.imapHost}:{provider.imapPort}</td>
                <td class="mono">{provider.smtpHost}:{provider.smtpPort}</td>
                <td>{provider.security === "implicit" ? "SSL/TLS" : "STARTTLS"}</td>
                <td class="subtle">{provider.auth}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
    </div>

    {:else if settingsTab === "about"}
    <div style="grid-column:1/-1">
    <section class="card">
      <h2 class="card-title">{$t("settings.about")}</h2>
      <dl class="kv">
        <dt>{$t("settings.version")}</dt>
        <dd>{$appInfo?.version ?? "0.1.0"}</dd>
        <dt>{$t("settings.dataDir")}</dt>
        <dd class="mono">{$appInfo?.dataDir ?? "—"}</dd>
        <dt>{$t("settings.archive")}</dt>
        <dd class="mono">{$appInfo?.archiveDir ?? "—"}</dd>
        <dt>{$t("settings.secretBackend")}</dt>
        <dd>{$appInfo?.secretBackend ?? "—"}</dd>
        <dt>{$t("settings.systemLanguage")}</dt>
        <dd>{$appInfo?.systemLocale ?? "—"}</dd>
        <dt>ОС</dt>
        <dd>{$appInfo?.os ?? "—"}</dd>
      </dl>
      <div class="hint" style="margin-top:12px">
        Лицензия MIT. Архив открытый: письма `.eml`, контакты `.vcf`, события `.ics`, файлы «как есть».
      </div>
      <div class="toolbar" style="margin-top:12px">
        <button class="btn" type="button" onclick={checkUpdates} disabled={checkingUpdate}>
          {checkingUpdate ? $t("settings.checkingUpdates") : $t("settings.checkUpdates")}
        </button>
        {#if pendingUpdate}
          <button class="btn btn-primary" type="button" onclick={installUpdate}>{$t("settings.installUpdate")}</button>
        {/if}
      </div>
      {#if updateStatus}
        <div class="hint" style="margin-top:6px">{updateStatus}</div>
      {/if}
    </section>
    </div>
    {/if}
  </div>
{/if}
