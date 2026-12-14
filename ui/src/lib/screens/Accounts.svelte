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
  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th>{$t("common.email")}</th>
          <th>{$t("common.provider")}</th>
          <th>Писем</th>
          <th>Объём писем</th>
          <th>Последний бэкап</th>
          {#each DATA_KINDS as kind}
            <th>{kindLabel(kind, $locale)}</th>
          {/each}
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each $accounts as view (view.account.id)}
          <tr>
            <td>
              <div class="email">{view.account.email}</div>
              <div class="subtle">{view.account.displayName ?? $t(view.account.enabled ? "common.enabled" : "common.disabled")}</div>
            </td>
            <td><span class="badge">{view.account.provider}</span></td>
            <td><strong>{view.mail.count.toLocaleString()}</strong></td>
            <td>{formatBytes(view.mail.bytes)}</td>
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
