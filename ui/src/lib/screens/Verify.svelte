<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { t } from "../i18n";
  import {
    accounts,
    lastVerifyReport,
    settings,
    toast,
    verifyLive
  } from "../stores";
  import type { VerifyReport } from "../types";
  import { formatDate, kindLabel, runStatusClass } from "../format";
  import Icon from "../components/Icon.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import AccountMultiSelect from "../components/AccountMultiSelect.svelte";

  let selectedIds = $state<number[]>([]);
  let includeFiles = $state(false);
  let runs = $state<VerifyReport[]>([]);
  let report = $state<VerifyReport | null>(null);
  let starting = $state(false);
  let error = $state<string | null>(null);
  let polling: ReturnType<typeof setInterval> | null = null;

  onMount(() => {
    void load();
    return () => {
      if (polling) clearInterval(polling);
    };
  });

  async function load() {
    try {
      const list = await api.listAccounts();
      accounts.set(list);
      selectedIds = list.map((view) => view.account.id);
      includeFiles = $settings?.verifyFiles ?? false;
      runs = await api.listVerifyRuns(30);
      report = $lastVerifyReport;
    } catch (cause) {
      error = String(cause);
    }
  }

  async function start() {
    if (selectedIds.length === 0) {
      toast("Выберите ящики для проверки", "warning");
      return;
    }
    starting = true;
    error = null;
    try {
      const runId = await api.startVerify(selectedIds, includeFiles);
      report = null;
      toast("Проверка запущена", "info");
      if (polling) clearInterval(polling);
      polling = setInterval(async () => {
        try {
          const current = await api.getVerifyReport(runId);
          if (current.finishedAt) {
            report = current;
            lastVerifyReport.set(current);
            runs = await api.listVerifyRuns(30);
            if (polling) clearInterval(polling);
            polling = null;
            starting = false;
          }
        } catch {
          /* still running or row not created yet */
        }
      }, 900);
    } catch (cause) {
      error = String(cause);
      starting = false;
    }
  }

  async function openReport(run: VerifyReport) {
    try {
      report = await api.getVerifyReport(run.id);
    } catch (cause) {
      toast("Не удалось загрузить отчёт", "error", String(cause));
    }
  }

  async function redownload() {
    if (!report) return;
    try {
      const count = await api.markForRedownload(report.id);
      toast(`Помечено для повторной загрузки: ${count}`, "success");
      report = { ...report, checked: report.checked };
    } catch (cause) {
      toast("Не удалось пометить элементы", "error", String(cause));
    }
  }
</script>

<div class="page-head">
  <div>
    <h1 class="page-title">{$t("verify.title")}</h1>
    <p class="page-subtitle">{$t("verify.subtitle")}</p>
  </div>
  <div class="page-actions">
    <button class="btn btn-primary" type="button" onclick={start} disabled={starting}>
      <Icon name="verify" size={15} /> {$t("verify.start")}
    </button>
  </div>
</div>

{#if error}
  <div class="warning" style="margin-bottom:16px">{error}</div>
{/if}

<div class="grid grid-3">
  <section class="card">
    <h2 class="card-title">Ящики</h2>
    <AccountMultiSelect
      accounts={$accounts}
      values={selectedIds}
      onchange={(ids) => (selectedIds = ids)}
    />
    <label class="check" style="margin-top:14px">
      <input type="checkbox" bind:checked={includeFiles} />
      <span>{$t("verify.includeFiles")}</span>
    </label>
  </section>

  <section class="card">
    <h2 class="card-title">{$t("verify.checked")}</h2>
    {#if $verifyLive}
      <div class="subtle" style="margin-bottom:8px">{$verifyLive.message ?? "…"}</div>
      <ProgressBar current={$verifyLive.current} total={$verifyLive.total} />
      <div class="subtle" style="margin-top:6px">{$verifyLive.current} / {$verifyLive.total}</div>
    {:else if report}
      <div class="grid grid-2">
        <div><div class="subtle">{$t("verify.checked")}</div><strong>{report.checked}</strong></div>
        <div><div class="subtle">{$t("verify.ok")}</div><strong>{report.ok}</strong></div>
        <div><div class="subtle">{$t("verify.corrupt")}</div><strong class="error-text">{report.corrupt}</strong></div>
        <div><div class="subtle">{$t("verify.missing")}</div><strong class="error-text">{report.missing}</strong></div>
        <div><div class="subtle">{$t("verify.skipped")}</div><strong>{report.skipped}</strong></div>
      </div>
    {:else}
      <div class="subtle">Запустите проверку, чтобы увидеть отчёт.</div>
    {/if}
  </section>

  <section class="card">
    <h2 class="card-title">{$t("verify.findings")}</h2>
    {#if report && report.findings.length > 0}
      <div class="subtle" style="margin-bottom:8px">{$t("verify.redownloadHint")}</div>
      <button class="btn btn-danger" type="button" onclick={redownload}>
        {$t("verify.redownload")}
      </button>
    {:else}
      <div class="subtle">{$t("verify.noFindings")}</div>
    {/if}
  </section>
</div>

{#if report && report.findings.length > 0}
  <div class="table-wrap" style="margin-top:18px">
    <table>
      <thead>
        <tr>
          <th>{$t("history.status")}</th>
          <th>{$t("dashboard.account")}</th>
          <th>Тип</th>
          <th>Файл</th>
          <th>SHA-256</th>
        </tr>
      </thead>
      <tbody>
        {#each report.findings as finding}
          <tr>
            <td><span class={runStatusClass(finding.status === "corrupt" ? "failed" : "partial")}>{finding.status}</span></td>
            <td>{finding.email}</td>
            <td>{kindLabel(finding.kind, "ru")}</td>
            <td class="mono" title={finding.relativePath}>{finding.relativePath}</td>
            <td class="mono" title={finding.expectedSha256}>{finding.expectedSha256.slice(0, 16)}…</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<h2 class="section-title" style="margin-top:24px">История проверок</h2>
{#if runs.length === 0}
  <div class="empty">Проверок пока не было</div>
{:else}
  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th>ID</th>
          <th>{$t("history.started")}</th>
          <th>{$t("verify.checked")}</th>
          <th>{$t("verify.corrupt")}</th>
          <th>{$t("verify.missing")}</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each runs as run (run.id)}
          <tr class="clickable" onclick={() => openReport(run)}>
            <td class="mono">{run.id.slice(0, 8)}</td>
            <td>{formatDate(run.startedAt)}</td>
            <td>{run.checked}</td>
            <td class="error-text">{run.corrupt}</td>
            <td class="error-text">{run.missing}</td>
            <td class="subtle">{run.finishedAt ? "завершена" : "выполняется"}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}
