<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { t, locale } from "../i18n";
  import {
    accountStatus,
    accounts,
    activeRuns,
    live,
    refreshAccounts,
    refreshActiveRuns,
    toast,
    type LiveProgress
  } from "../stores";
  import { DATA_KINDS, type AccountStatus, type AccountView, type DataKind, type DiskSpace } from "../types";
  import { formatBytes, formatDate, formatGigabytes, kindLabel, runStatusClass } from "../format";
  import StatusDot from "../components/StatusDot.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import Modal from "../components/Modal.svelte";
  import Icon from "../components/Icon.svelte";

  let loading = $state(true);
  let error = $state<string | null>(null);
  let selected = $state<{ view: AccountView; kind: DataKind; status: AccountStatus } | null>(null);
  let busy = $state<string | null>(null);
  let exporting = $state(false);
  let search = $state("");
  let disk = $state<DiskSpace | null>(null);
  type SortKey = "email" | "mailCount" | "mailBytes" | "lastBackup" | `kind:${DataKind}`;
  let sortKey = $state<SortKey>("email");
  let sortDir = $state<1 | -1>(1);

  const kpiMailboxes = $derived($accounts.length);
  const kpiEnabled = $derived($accounts.filter((view) => view.account.enabled).length);
  const kpiMailBytes = $derived($accounts.reduce((sum, view) => sum + view.mail.bytes, 0));
  const kpiMessages = $derived($accounts.reduce((sum, view) => sum + view.mail.count, 0));
  const kpiErrors = $derived(
    $accounts.filter((view) =>
      DATA_KINDS.some((kind) => accountStatus(view, kind).state === "error")
    ).length
  );

  const visibleAccounts = $derived.by(() => {
    const needle = search.trim().toLowerCase();
    const list = $accounts.filter(
      (view) => !needle || view.account.email.toLowerCase().includes(needle)
    );
    const rank = (state: string) =>
      state === "error" ? 4 : state === "running" ? 3 : state === "ok" ? 2 : state === "never" ? 1 : 0;
    list.sort((left, right) => {
      let result = 0;
      if (sortKey === "email") {
        result = left.account.email.localeCompare(right.account.email);
      } else if (sortKey === "mailCount") {
        result = left.mail.count - right.mail.count;
      } else if (sortKey === "mailBytes") {
        result = left.mail.bytes - right.mail.bytes;
      } else if (sortKey === "lastBackup") {
        result =
          (left.mail.lastBackupAt ? Date.parse(left.mail.lastBackupAt) : 0) -
          (right.mail.lastBackupAt ? Date.parse(right.mail.lastBackupAt) : 0);
      } else {
        const kind = sortKey.slice(5) as DataKind;
        result = rank(accountStatus(left, kind).state) - rank(accountStatus(right, kind).state);
      }
      return result * sortDir;
    });
    return list;
  });

  function sortBy(key: SortKey) {
    if (sortKey === key) sortDir = sortDir === 1 ? -1 : 1;
    else {
      sortKey = key;
      sortDir = 1;
    }
  }

  function sortMark(key: SortKey): string {
    return sortKey === key ? (sortDir === 1 ? " ↑" : " ↓") : "";
  }

  onMount(() => {
    void load();
    const timer = setInterval(() => {
      void refreshActiveRuns().catch(() => {});
    }, 3000);
    return () => clearInterval(timer);
  });

  async function load() {
    loading = true;
    error = null;
    try {
      await Promise.all([refreshAccounts(), refreshActiveRuns(), loadDisk()]);
    } catch (cause) {
      error = String(cause);
    } finally {
      loading = false;
    }
  }

  async function loadDisk() {
    try {
      disk = await api.getDiskSpace();
    } catch {
      disk = null;
    }
  }

  async function exportExcel() {
    if (exporting) return;
    exporting = true;
    try {
      const path = await api.exportDashboardXlsx();
      toast(`Excel: ${path}`, "success");
    } catch (cause) {
      toast($t("dashboard.exportFailed"), "error", String(cause));
    } finally {
      exporting = false;
    }
  }

  async function backupAll() {
    if (busy) return;
    busy = "all";
    try {
      await api.startBackup([]);
      toast("Резервное копирование запущено", "info");
      await refreshActiveRuns();
    } catch (cause) {
      toast("Не удалось запустить бэкап", "error", String(cause));
    } finally {
      busy = null;
    }
  }

  async function backupOne(view: AccountView) {
    try {
      await api.startBackup([view.account.id]);
      toast(`Бэкап ${view.account.email} запущен`, "info");
      await refreshActiveRuns();
    } catch (cause) {
      toast("Не удалось запустить бэкап", "error", String(cause));
    }
  }

  async function stop(runId: string) {
    try {
      await api.stopBackup(runId);
      toast("Остановка запрошена: текущий элемент будет дописан, архив не пострадает", "warning");
      await refreshActiveRuns();
    } catch (cause) {
      toast("Не удалось остановить запуск", "error", String(cause));
    }
  }

  function openStatus(view: AccountView, kind: DataKind) {
    selected = { view, kind, status: accountStatus(view, kind) };
  }

  function progressFor(runId: string): LiveProgress[] {
    return Object.values($live)
      .filter((item) => item.runId === runId)
      .sort((a, b) => a.email.localeCompare(b.email));
  }

  function statusText(status: AccountStatus): string {
    if (status.state === "notconfigured") return "—";
    if (status.state === "never") return $t("status.never");
    if (status.state === "running") return $t("status.running");
    if (status.state === "cancelled") return $t("run.cancelled");
    if (status.state === "error") return $t("status.error");
    return $t("status.ok");
  }
</script>

<div class="page-head">
  <div>
    <h1 class="page-title">{$t("dashboard.title")}</h1>
    <p class="page-subtitle">{$t("dashboard.subtitle")}</p>
  </div>
  <div class="page-actions">
    <button class="btn" type="button" onclick={load} disabled={loading}>
      <Icon name="refresh" size={15} /> {$t("common.refresh")}
    </button>
    <button class="btn" type="button" onclick={exportExcel} disabled={exporting || $accounts.length === 0}>
      <Icon name="download" size={15} /> {exporting ? $t("dashboard.exporting") : $t("dashboard.exportExcel")}
    </button>
    <button class="btn btn-primary" type="button" onclick={backupAll} disabled={!!busy || $accounts.length === 0}>
      <Icon name="play" size={14} /> {$t("dashboard.backupAll")}
    </button>
  </div>
</div>

{#if error}
  <div class="warning" style="margin-bottom:16px">{error}</div>
{/if}

<section class="kpi-grid">
  <div class="card tight kpi-card">
    <div class="kpi-label">{$t("dashboard.kpiMailboxes")}</div>
    <div class="kpi-value">{kpiMailboxes}</div>
    <div class="kpi-hint">
      {$t("dashboard.kpiEnabled").replace("{count}", String(kpiEnabled))}
    </div>
  </div>
  <div class="card tight kpi-card">
    <div class="kpi-label">{$t("dashboard.kpiMailSize")}</div>
    <div class="kpi-value">{formatGigabytes(kpiMailBytes)}</div>
    <div class="kpi-hint">
      {$t("dashboard.kpiMessages").replace("{count}", kpiMessages.toLocaleString())}
    </div>
  </div>
  <div class="card tight kpi-card">
    <div class="kpi-label">{$t("dashboard.kpiFreeDisk")}</div>
    <div class="kpi-value">{disk ? formatBytes(disk.availableBytes, $locale) : "—"}</div>
    <div class="kpi-hint">
      {disk
        ? $t("dashboard.kpiDiskTotal").replace("{total}", formatBytes(disk.totalBytes, $locale))
        : $t("dashboard.kpiDiskUnknown")}
    </div>
  </div>
  <div class="card tight kpi-card" class:error={kpiErrors > 0}>
    <div class="kpi-label">{$t("dashboard.kpiErrors")}</div>
    <div class="kpi-value">{kpiErrors}</div>
    <div class="kpi-hint">
      {kpiErrors > 0
        ? $t("dashboard.kpiErrorsHint")
        : $t("dashboard.kpiNoErrors")}
    </div>
  </div>
</section>

<section class="card" style="margin-bottom:18px">
  <div class="card-title">
    <span>{$t("dashboard.active")}</span>
    <span class="sub">{$activeRuns.length}</span>
  </div>
  {#if $activeRuns.length === 0}
    <div class="subtle">{$t("dashboard.noActive")}</div>
  {:else}
    <div class="runs-list">
      {#each $activeRuns as run (run.runId)}
        <div class="card tight run-card" style="box-shadow:none">
          <div class="run-head">
            <div>
              <div style="font-weight:650">
                {run.emails.length > 5
                  ? `${run.emails.slice(0, 5).join(", ")} +${run.emails.length - 5}`
                  : run.emails.join(", ")}
              </div>
              <div class="subtle">{$t(`trigger.${run.trigger}`)} · {new Date(run.startedAt).toLocaleTimeString()}</div>
            </div>
            <button class="btn btn-sm btn-danger" type="button" onclick={() => stop(run.runId)}>
              <Icon name="stop" size={12} /> {$t("common.stop")}
            </button>
          </div>
          {#if progressFor(run.runId).length === 0}
            <div class="subtle">Подготовка…</div>
          {:else}
            {#each progressFor(run.runId) as item}
              <div class="run-progress">
                <div class="run-progress-head">
                  <span>{item.email} · {item.kind ? kindLabel(item.kind, $locale) : ""}</span>
                  <span class="run-progress-meta">
                    <span
                      class="run-state"
                      class:ok={item.status === "ok"}
                      class:error={item.status === "error"}
                      class:cancelled={item.status === "cancelled"}
                    >
                      {item.status === "ok"
                        ? $t("status.ok")
                        : item.status === "error"
                          ? $t("status.error")
                          : item.status === "cancelled"
                            ? $t("run.cancelled")
                            : $t("status.running")}
                    </span>
                    <span>{item.current}{item.total ? ` / ${item.total}` : ""}</span>
                  </span>
                </div>
                <ProgressBar current={item.current} total={item.total} />
                {#if item.message}
                  <div class="subtle" style="margin-top:3px">{item.message}</div>
                {/if}
              </div>
            {/each}
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</section>

{#if $accounts.length === 0 && !loading}
  <div class="empty">
    <strong>{$t("accounts.title")}</strong>
    Добавьте первый ящик, чтобы начать резервное копирование.
    <div style="margin-top:14px">
      <a class="btn btn-primary" href="#/accounts">{$t("accounts.add")}</a>
    </div>
  </div>
{:else}
  <div class="toolbar" style="margin-bottom:12px">
    <input
      class="input"
      style="max-width:320px"
      type="search"
      placeholder={$t("dashboard.search")}
      bind:value={search}
    />
    {#if search.trim()}
      <span class="subtle">{visibleAccounts.length} / {$accounts.length}</span>
    {/if}
  </div>
  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th>
            <button class="th-sort" type="button" onclick={() => sortBy("email")}>
              {$t("dashboard.account")}{sortMark("email")}
            </button>
          </th>
          <th>
            <button class="th-sort" type="button" onclick={() => sortBy("mailCount")}>
              {$t("dashboard.mailCount")}{sortMark("mailCount")}
            </button>
          </th>
          <th>
            <button class="th-sort" type="button" onclick={() => sortBy("mailBytes")}>
              {$t("dashboard.mailBytes")}{sortMark("mailBytes")}
            </button>
          </th>
          <th>
            <button class="th-sort" type="button" onclick={() => sortBy("lastBackup")}>
              {$t("dashboard.lastBackup")}{sortMark("lastBackup")}
            </button>
          </th>
          {#each DATA_KINDS as kind}
            <th>
              <button class="th-sort" type="button" onclick={() => sortBy(`kind:${kind}`)}>
                {kindLabel(kind, $locale)}{sortMark(`kind:${kind}`)}
              </button>
            </th>
          {/each}
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#if visibleAccounts.length === 0}
          <tr><td colspan={DATA_KINDS.length + 5} class="subtle">{$t("dashboard.noMatches")}</td></tr>
        {/if}
        {#each visibleAccounts as view (view.account.id)}
          <tr>
            <td>
              <div style="display:flex;align-items:center;gap:10px">
                <div
                  style="width:34px;height:34px;border-radius:50%;display:grid;place-items:center;background:var(--accent-soft);color:var(--accent);font-weight:700;flex:none"
                >
                  {view.account.email.slice(0, 1).toUpperCase()}
                </div>
                <div>
                  <div class="email">{view.account.email}</div>
                  <div class="subtle">
                    {view.account.provider} · {$t(view.account.enabled ? "common.enabled" : "common.disabled")}
                  </div>
                </div>
              </div>
            </td>
            <td><strong>{view.mail.count.toLocaleString()}</strong></td>
            <td>{formatBytes(view.mail.bytes, $locale)}</td>
            <td class="subtle" title={view.mail.lastBackupAt ?? ""}>{formatDate(view.mail.lastBackupAt)}</td>
            {#each DATA_KINDS as kind}
              {@const status = accountStatus(view, kind)}
              <td>
                <button
                  type="button"
                  class="status-cell {status.state}"
                  onclick={() => openStatus(view, kind)}
                  title={status.lastError ?? statusText(status)}
                >
                  <StatusDot state={status.state} />
                  <span>{statusText(status)}</span>
                </button>
              </td>
            {/each}
            <td style="text-align:right">
              <button class="btn btn-sm" type="button" onclick={() => backupOne(view)}>
                <Icon name="play" size={11} /> {$t("common.backup")}
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<Modal
  open={selected !== null}
  title={selected ? `${selected.view.account.email} · ${kindLabel(selected.kind, $locale)}` : ""}
  onclose={() => (selected = null)}
>
  {#if selected}
    <div style="display:flex;align-items:center;gap:10px;margin-bottom:12px">
      <StatusDot state={selected.status.state} size={12} />
      <strong>{statusText(selected.status)}</strong>
    </div>
    {#if selected.status.lastError}
      <div class="field">
        <div class="field-label">{$t("dashboard.lastError")}</div>
        <div class="warning mono" style="white-space:pre-wrap">{selected.status.lastError}</div>
      </div>
    {/if}
    {#if selected.status.lastSuccessAt}
      <div class="field">
        <div class="field-label">{$t("dashboard.lastSuccess")}</div>
        <div>{new Date(selected.status.lastSuccessAt).toLocaleString()}</div>
      </div>
    {/if}
    {#if selected.status.state === "notconfigured"}
      <div class="hint">
        Пароль приложения для этого типа данных не задан, поэтому он пропускается. Откройте
        «Пароли» на странице ящиков.
      </div>
    {/if}
    <div style="display:flex;gap:8px;margin-top:16px">
      <a class="btn" href="#/accounts">{$t("accounts.passwords")}</a>
      <button class="btn btn-primary" type="button" onclick={() => { if (selected) { void backupOne(selected.view); selected = null; } }}>
        {$t("common.backup")}
      </button>
    </div>
  {/if}
</Modal>

<style>
  .kpi-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 12px;
    margin-bottom: 18px;
  }
  .kpi-card {
    min-width: 0;
  }
  .kpi-card.error .kpi-value {
    color: var(--danger, #ef4444);
  }
  .kpi-label {
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .kpi-value {
    font-size: 26px;
    font-weight: 700;
    line-height: 1.2;
    margin: 6px 0 2px;
  }
  .kpi-hint {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  @media (max-width: 900px) {
    .kpi-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  @media (max-width: 520px) {
    .kpi-grid {
      grid-template-columns: 1fr;
    }
  }
  .th-sort {
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    font-weight: 650;
    padding: 0;
    cursor: pointer;
    text-align: left;
  }
  .th-sort:hover {
    color: var(--accent);
  }
  .runs-list {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
  }
  .run-progress {
    padding: 8px 0;
    border-top: 1px solid var(--border);
  }
  .run-progress-head {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 5px;
    color: var(--muted);
    font-size: 12px;
  }
  .run-progress-meta {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    white-space: nowrap;
  }
  .run-state {
    color: var(--accent);
    font-weight: 650;
  }
  .run-state.ok {
    color: var(--success, #22c55e);
  }
  .run-state.error {
    color: var(--danger, #ef4444);
  }
  .run-state.cancelled {
    color: var(--warning, #f59e0b);
  }
</style>
