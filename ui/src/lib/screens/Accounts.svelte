<script lang="ts">
  import { onMount } from "svelte";
  import { api, saveTextFile } from "../api";
  import { get } from "svelte/store";
  import { t, locale } from "../i18n";
  import {
    accountStatus,
    accounts,
    appInfo,
    refreshAccounts,
    toast
  } from "../stores";
  import { DATA_KINDS, type AccountView, type DataKind, type SecretKind } from "../types";
  import { formatBytes, formatDate, kindLabel } from "../format";
  import StatusDot from "../components/StatusDot.svelte";
  import Modal from "../components/Modal.svelte";
  import Icon from "../components/Icon.svelte";
  import AccountForm from "../components/AccountForm.svelte";

  let loading = $state(true);
  let error = $state<string | null>(null);
  let showForm = $state(false);
  let editing = $state<AccountView | null>(null);
  let passwordsFor = $state<AccountView | null>(null);
  let passwordValues = $state<Record<DataKind, string>>({
    mail: "",
    files: "",
    contacts: "",
    calendar: ""
  });
  let deleteTarget = $state<AccountView | null>(null);
  let deleteArchive = $state(false);
  let fileInput: HTMLInputElement | undefined = $state();
  let importing = $state(false);
  type SortKey = "email" | "provider" | "mailCount" | "mailBytes" | "lastBackup" | `kind:${DataKind}`;
  const PAGE_SIZES = [10, 25, 50, 100];
  let searchQuery = $state("");
  let sortKey = $state<SortKey>("email");
  let sortDir = $state<1 | -1>(1);
  let page = $state(1);
  let pageSize = $state(25);

  const statusRank = (state: string) =>
    state === "error" ? 4 : state === "running" ? 3 : state === "ok" ? 2 : state === "never" ? 1 : 0;

  const filteredAccounts = $derived.by(() => {
    const needle = searchQuery.trim().toLowerCase();
    return $accounts.filter(
      (view) => !needle || view.account.email.toLowerCase().includes(needle)
    );
  });

  const sortedAccounts = $derived.by(() => {
    const list = [...filteredAccounts];
    list.sort((left, right) => {
      let result = 0;
      if (sortKey === "email") {
        result = left.account.email.localeCompare(right.account.email);
      } else if (sortKey === "provider") {
        result = left.account.provider.localeCompare(right.account.provider);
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
        result = statusRank(accountStatus(left, kind).state) - statusRank(accountStatus(right, kind).state);
      }
      if (result === 0) {
        result = left.account.email.localeCompare(right.account.email);
      }
      return result * sortDir;
    });
    return list;
  });

  const pageCount = $derived(Math.max(1, Math.ceil(sortedAccounts.length / pageSize)));
  const safePage = $derived(Math.min(Math.max(1, page), pageCount));
  const pageStart = $derived((safePage - 1) * pageSize);
  const pagedAccounts = $derived(sortedAccounts.slice(pageStart, pageStart + pageSize));
  const firstShown = $derived(sortedAccounts.length === 0 ? 0 : pageStart + 1);
  const lastShown = $derived(Math.min(pageStart + pagedAccounts.length, sortedAccounts.length));

  function sortBy(key: SortKey) {
    if (sortKey === key) {
      sortDir = sortDir === 1 ? -1 : 1;
    } else {
      sortKey = key;
      sortDir = 1;
    }
    page = 1;
  }

  function sortMark(key: SortKey): string {
    return sortKey === key ? (sortDir === 1 ? " ↑" : " ↓") : "";
  }

  function ariaSort(key: SortKey): "ascending" | "descending" | "none" {
    return sortKey === key ? (sortDir === 1 ? "ascending" : "descending") : "none";
  }

  function changePage(next: number) {
    page = Math.min(Math.max(1, next), pageCount);
  }

  function changePageSize(event: Event) {
    const value = Number((event.currentTarget as HTMLSelectElement).value);
    if (Number.isFinite(value) && value > 0) {
      pageSize = value;
      page = 1;
    }
  }

  onMount(() => {
    void load();
  });

  async function load() {
    loading = true;
    error = null;
    try {
      await refreshAccounts();
    } catch (cause) {
      error = String(cause);
    } finally {
      loading = false;
    }
  }

  function openAdd() {
    editing = null;
    showForm = true;
  }

  function openEdit(view: AccountView) {
    editing = view;
    showForm = true;
  }

  function openPasswords(view: AccountView) {
    passwordsFor = view;
    passwordValues = { mail: "", files: "", contacts: "", calendar: "" };
  }

  async function savePasswords() {
    if (!passwordsFor) return;
    let changed = 0;
    try {
      for (const kind of DATA_KINDS) {
        const value = passwordValues[kind].trim();
        if (value) {
          await api.setSecret(passwordsFor.account.id, kind as SecretKind, value);
          changed += 1;
        }
      }
      if (changed === 0) {
        toast("Пустые поля не меняют сохранённые пароли", "info");
        return;
      }
      toast(`Сохранено паролей: ${changed}`, "success");
      passwordsFor = null;
      await refreshAccounts();
    } catch (cause) {
      toast("Не удалось сохранить пароли", "error", String(cause));
    }
  }

  async function clearSecret(kind: DataKind) {
    if (!passwordsFor) return;
    if (!confirm(`${get(t)("common.delete")}? ${kindLabel(kind, get(locale))}`)) return;
    try {
      await api.setSecret(passwordsFor.account.id, kind as SecretKind, null);
      toast("Пароль удалён", "info");
      await refreshAccounts();
      passwordsFor = (await refreshAccounts()).find((view) => view.account.id === passwordsFor?.account.id) ?? null;
    } catch (cause) {
      toast("Не удалось удалить пароль", "error", String(cause));
    }
  }

  async function test(view: AccountView) {
    try {
      const results = await api.testConnection(view.account.id, []);
      const ok = results.filter((item) => item.ok).length;
      const failed = results.filter((item) => !item.ok);
      if (failed.length === 0) {
        toast(`${view.account.email}: все проверки успешны (${ok})`, "success");
      } else {
        toast(
          `${view.account.email}: успешно ${ok}, ошибок ${failed.length}`,
          "error",
          failed.map((item) => `${kindLabel(item.kind, "ru")}: ${item.error ?? "ошибка"}`).join("\n")
        );
      }
    } catch (cause) {
      toast("Проверка не удалась", "error", String(cause));
    }
  }

  async function onImport(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    importing = true;
    try {
      const content = await file.text();
      const report = await api.importAccounts(content);
      toast(
        `Импорт: создано ${report.created}, обновлено ${report.updated}`,
        report.errors.length ? "warning" : "success",
        report.errors.join("\n") || report.warning
      );
      await refreshAccounts();
    } catch (cause) {
      toast("Импорт не удался", "error", String(cause));
    } finally {
      importing = false;
      input.value = "";
    }
  }

  async function downloadTemplate() {
    try {
      const path = await saveTextFile(
        "mailbackup-accounts.csv",
        await api.exportTemplate(),
        "CSV-шаблон",
        ["csv"]
      );
      if (path) {
        toast(`Файл сохранён: ${path}`, "success");
      }
    } catch (cause) {
      toast("Не удалось сохранить шаблон", "error", String(cause));
    }
  }

  async function confirmDelete() {
    if (!deleteTarget) return;
    try {
      await api.deleteAccount(deleteTarget.account.id, deleteArchive);
      toast("Ящик удалён", "success");
      deleteTarget = null;
      await refreshAccounts();
    } catch (cause) {
      toast("Не удалось удалить ящик", "error", String(cause));
    }
  }
</script>

<div class="page-head">
  <div>
    <h1 class="page-title">{$t("accounts.title")}</h1>
    <p class="page-subtitle">{$t("accounts.subtitle")}</p>
  </div>
  <div class="page-actions">
    <button class="btn" type="button" onclick={() => fileInput?.click()} disabled={importing}>
      <Icon name="download" size={15} /> {$t("accounts.import")}
    </button>
    <button class="btn" type="button" onclick={downloadTemplate}>
      {$t("accounts.template")}
    </button>
    <button class="btn btn-primary" type="button" onclick={openAdd}>
      <Icon name="plus" size={15} /> {$t("accounts.add")}
    </button>
    <input
      type="file"
      accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values"
      bind:this={fileInput}
      onchange={onImport}
      style="display:none"
    />
  </div>
</div>

{#if error}
  <div class="warning" style="margin-bottom:16px">{error}</div>
{/if}

<div class="warning" style="margin-bottom:16px">
  <strong>{$t("accounts.passwordsHint")}</strong>
  <div style="margin-top:4px">
    {$t("accounts.passwordsStored").replace(
      "{backend}",
      $appInfo?.secretBackend ?? $t("settings.secrets")
    )}
  </div>
</div>

{#if $accounts.length === 0 && !loading}
  <div class="empty">
    <strong>{$t("accounts.add")}</strong>
    Импортируйте CSV/TSV или добавьте ящик вручную.
  </div>
{:else}
  <div class="toolbar" style="margin-bottom:12px">
    <input
      class="input accounts-search"
      type="search"
      placeholder={$t("accounts.searchPlaceholder")}
      aria-label={$t("accounts.searchLabel")}
      bind:value={searchQuery}
      oninput={() => (page = 1)}
    />
    {#if searchQuery.trim()}
      <span class="subtle">Найдено: {sortedAccounts.length} из {$accounts.length}</span>
      <button class="btn btn-ghost btn-sm" type="button" onclick={() => { searchQuery = ""; page = 1; }}>
        Сбросить
      </button>
    {/if}
  </div>
  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th aria-sort={ariaSort("email")}>
            <button class="th-sort" type="button" onclick={() => sortBy("email")}>{$t("common.email")}{sortMark("email")}</button>
          </th>
          <th aria-sort={ariaSort("provider")}>
            <button class="th-sort" type="button" onclick={() => sortBy("provider")}>{$t("common.provider")}{sortMark("provider")}</button>
          </th>
          <th aria-sort={ariaSort("mailCount")}>
            <button class="th-sort" type="button" onclick={() => sortBy("mailCount")}>Писем{sortMark("mailCount")}</button>
          </th>
          <th aria-sort={ariaSort("mailBytes")}>
            <button class="th-sort" type="button" onclick={() => sortBy("mailBytes")}>Объём писем{sortMark("mailBytes")}</button>
          </th>
          <th aria-sort={ariaSort("lastBackup")}>
            <button class="th-sort" type="button" onclick={() => sortBy("lastBackup")}>Последний бэкап{sortMark("lastBackup")}</button>
          </th>
          {#each DATA_KINDS as kind}
            <th aria-sort={ariaSort(`kind:${kind}`)}>
              <button class="th-sort" type="button" onclick={() => sortBy(`kind:${kind}`)}>
                {kindLabel(kind, $locale)}{sortMark(`kind:${kind}`)}
              </button>
            </th>
          {/each}
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#if pagedAccounts.length === 0}
          <tr>
            <td colspan={DATA_KINDS.length + 6} class="subtle" style="padding:16px">Ящики с таким email не найдены</td>
          </tr>
        {/if}
        {#each pagedAccounts as view (view.account.id)}
          <tr>
            <td>
              <div class="email">{view.account.email}</div>
              <div class="subtle">{view.account.displayName ?? $t(view.account.enabled ? "common.enabled" : "common.disabled")}</div>
            </td>
            <td><span class="badge">{view.account.provider}</span></td>
            <td><strong>{view.mail.count.toLocaleString()}</strong></td>
            <td>{formatBytes(view.mail.bytes, $locale)}</td>
            <td class="subtle" title={view.mail.lastBackupAt ?? ""}>{formatDate(view.mail.lastBackupAt)}</td>
            {#each DATA_KINDS as kind}
              {@const status = accountStatus(view, kind)}
              <td>
                <div style="display:flex;align-items:center;gap:7px">
                  <StatusDot state={status.state} />
                  <span class="subtle">{view.secrets[kind] ? "пароль есть" : "—"}</span>
                </div>
              </td>
            {/each}
            <td>
              <div class="toolbar" style="justify-content:flex-end">
                <button class="btn btn-sm" type="button" onclick={() => openPasswords(view)}>
                  {$t("accounts.passwords")}
                </button>
                <button class="btn btn-sm" type="button" onclick={() => test(view)}>
                  {$t("accounts.test")}
                </button>
                <button class="btn btn-sm" type="button" onclick={() => openEdit(view)}>
                  {$t("common.edit")}
                </button>
                <button
                  class="btn btn-sm btn-danger"
                  type="button"
                  onclick={() => { deleteTarget = view; deleteArchive = false; }}
                >
                  {$t("common.delete")}
                </button>
              </div>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  <div class="toolbar accounts-pager">
    <span class="muted">Показано {firstShown}–{lastShown} из {sortedAccounts.length}</span>
    <div class="accounts-pager-controls">
      <label class="accounts-page-size">
        <span>На странице</span>
        <select class="select" value={pageSize} onchange={changePageSize} aria-label="Ящиков на странице">
          {#each PAGE_SIZES as size}
            <option value={size}>{size}</option>
          {/each}
        </select>
      </label>
      <button class="btn btn-ghost btn-sm" type="button" disabled={safePage <= 1} onclick={() => changePage(safePage - 1)}>Назад</button>
      <span class="muted">Страница {safePage} из {pageCount}</span>
      <button class="btn btn-ghost btn-sm" type="button" disabled={safePage >= pageCount} onclick={() => changePage(safePage + 1)}>Вперёд</button>
    </div>
  </div>
{/if}

<AccountForm
  open={showForm}
  account={editing}
  onclose={() => (showForm = false)}
  onsaved={() => void refreshAccounts()}
/>

<Modal open={passwordsFor !== null} title={$t("accounts.passwordsTitle")} onclose={() => (passwordsFor = null)}>
  {#if passwordsFor}
    <div class="subtle" style="margin-bottom:12px">{passwordsFor.account.email}</div>
    <div class="warning" style="margin-bottom:14px">{$t("accounts.passwordsHint")}</div>
    {#each DATA_KINDS as kind}
      {@const present = passwordsFor.secrets[kind]}
      <div class="secret-row" style="margin-bottom:12px">
        <div class="field">
          <label for={`pw-${kind}`}>
            {$t(`accounts.${kind}Password`)} · {present ? $t("accounts.set") : $t("accounts.notSet")}
          </label>
          <input
            id={`pw-${kind}`}
            class="input"
            type="password"
            placeholder={$t("accounts.keepEmpty")}
            bind:value={passwordValues[kind]}
            autocomplete="new-password"
          />
        </div>
        {#if present}
          <button class="btn btn-danger" type="button" onclick={() => clearSecret(kind)}>
            Удалить
          </button>
        {/if}
      </div>
    {/each}
    <div class="subtle">
      Тип пароля зависит от сервиса: для почты, файлов, контактов и календаря
      могут требоваться отдельные пароли приложений.
    </div>
  {/if}
  {#snippet footer()}
    <button class="btn" type="button" onclick={() => (passwordsFor = null)}>{$t("common.cancel")}</button>
    <button class="btn btn-primary" type="button" onclick={savePasswords}>{$t("common.save")}</button>
  {/snippet}
</Modal>

<style>
  .accounts-search {
    max-width: 340px;
  }
  .accounts-pager {
    justify-content: space-between;
    margin-top: 12px;
  }
  .accounts-pager-controls {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 8px;
  }
  .accounts-page-size {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .accounts-page-size .select {
    width: auto;
    padding: 5px 8px;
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
    white-space: nowrap;
  }
  .th-sort:hover {
    color: var(--accent);
  }
</style>

<Modal open={deleteTarget !== null} title={$t("accounts.deleteTitle")} onclose={() => (deleteTarget = null)}>
  {#if deleteTarget}
    <div class="subtle" style="margin-bottom:12px">{deleteTarget.account.email}</div>
    <p>{$t("accounts.deleteText")}</p>
    <label class="check">
      <input type="checkbox" bind:checked={deleteArchive} />
      <span>{$t("accounts.deleteArchive")}</span>
    </label>
  {/if}
  {#snippet footer()}
    <button class="btn" type="button" onclick={() => (deleteTarget = null)}>{$t("common.cancel")}</button>
    <button class="btn btn-danger" type="button" onclick={confirmDelete}>{$t("common.delete")}</button>
  {/snippet}
</Modal>
