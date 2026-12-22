<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { t, locale } from "../i18n";
  import { translateLegacy } from "../legacy-i18n";
  import { toast } from "../stores";
  import type { BackupRun, RunDetails } from "../types";
  import { formatBytes, formatDate, kindLabel, runStatusClass } from "../format";
  import Icon from "../components/Icon.svelte";
  import Modal from "../components/Modal.svelte";

  let runs = $state<BackupRun[]>([]);
  let selected = $state<RunDetails | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);

  onMount(() => {
    void load();
  });

  async function load() {
    loading = true;
    error = null;
    try {
      runs = await api.listRuns(100);
    } catch (cause) {
      error = String(cause);
    } finally {
      loading = false;
    }
  }

  async function openRun(run: BackupRun) {
    try {
      selected = await api.runDetails(run.id);
    } catch (cause) {
      toast("Не удалось загрузить запуск", "error", String(cause));
    }
  }

  function runLabel(status: string): string {
    return $t(`run.${status}`);
  }

  function translatedError(value: string | null | undefined): string {
    if (!value) return "—";
    return value
      .split("\n")
      .map((line) => translateLegacy(line, $locale))
      .join("\n");
  }
</script>

<div class="page-head">
  <div>
    <h1 class="page-title">{$t("history.title")}</h1>
    <p class="page-subtitle">{$t("history.subtitle")}</p>
  </div>
  <div class="page-actions">
    <button class="btn" type="button" onclick={load} disabled={loading}>
      <Icon name="refresh" size={15} /> {$t("common.refresh")}
    </button>
  </div>
</div>

{#if error}
  <div class="warning" style="margin-bottom:16px">{error}</div>
{/if}

{#if runs.length === 0 && !loading}
  <div class="empty">{$t("history.noRuns")}</div>
{:else}
  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th>{$t("history.run")}</th>
          <th>{$t("history.status")}</th>
          <th>{$t("history.trigger")}</th>
          <th>{$t("history.started")}</th>
          <th>{$t("history.accounts")}</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each runs as run (run.id)}
          <tr class="clickable" onclick={() => openRun(run)}>
            <td class="mono">{run.id.slice(0, 8)}</td>
            <td><span class={runStatusClass(run.status)}>{runLabel(run.status)}</span></td>
            <td>{$t(`trigger.${run.trigger}`)}</td>
            <td>{formatDate(run.startedAt)}</td>
            <td>{run.accountsDone} / {run.accountsTotal}{#if run.accountsFailed} · {$t("history.errors")} {run.accountsFailed}{/if}</td>
            <td class="subtle">{run.stats ? formatBytes(run.stats.bytes, $locale) : ""}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<Modal
  open={selected !== null}
  title={selected ? `${$t("history.details")} ${selected.run.id.slice(0, 8)}` : ""}
  wide
  onclose={() => (selected = null)}
>
  {#if selected}
    <div class="grid grid-4" style="margin-bottom:16px">
      <div class="card tight">
        <div class="subtle">{$t("history.status")}</div>
        <div><span class={runStatusClass(selected.run.status)}>{runLabel(selected.run.status)}</span></div>
      </div>
      <div class="card tight">
        <div class="subtle">{$t("history.started")}</div>
        <div>{formatDate(selected.run.startedAt)}</div>
      </div>
      <div class="card tight">
        <div class="subtle">{$t("history.accounts")}</div>
        <div>{selected.run.accountsDone} / {selected.run.accountsTotal}</div>
      </div>
      <div class="card tight">
        <div class="subtle">{$t("history.size")}</div>
        <div>{formatBytes(selected.run.stats?.bytes ?? 0, $locale)}</div>
      </div>
    </div>

    {#if selected.run.error}
      <div class="warning mono" style="white-space:pre-wrap;margin-bottom:14px">{translatedError(selected.run.error)}</div>
    {/if}

    <div class="table-wrap">
      <table>
        <thead>
          <tr>
            <th>{$t("dashboard.account")}</th>
            <th>{$t("history.status")}</th>
            <th>{kindLabel("mail", $locale)}</th>
            <th>{kindLabel("files", $locale)}</th>
            <th>{kindLabel("contacts", $locale)}</th>
            <th>{kindLabel("calendar", $locale)}</th>
            <th>{$t("history.error")}</th>
          </tr>
        </thead>
        <tbody>
          {#each selected.accounts as account (account.email)}
            <tr>
              <td class="email">{account.email}</td>
              <td><span class={runStatusClass(account.status)}>{runLabel(account.status)}</span></td>
              <td>{account.stats?.mailItems ?? 0}</td>
              <td>{account.stats?.files ?? 0}</td>
              <td>{account.stats?.contacts ?? 0}</td>
              <td>{account.stats?.calendar ?? 0}</td>
              <td class="subtle" title={translatedError(account.error)}>{account.error ? translatedError(account.error).slice(0, 80) : "—"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</Modal>
