<script lang="ts">
  import { onMount } from "svelte";
  import { api, saveTextFile } from "../api";
  import { t, locale } from "../i18n";
  import { accounts, restoreLive, toast } from "../stores";
  import {
    DATA_KINDS,
    type AccountView,
    type DataKind,
    type RestoreJob,
    type Snapshot
  } from "../types";
  import { formatDate, kindLabel, runStatusClass } from "../format";
  import Icon from "../components/Icon.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import AccountSelect from "../components/AccountSelect.svelte";

  let sourceId = $state<number | null>(null);
  let targetEmail = $state("");
  let snapshotId = $state("");
  let snapshots = $state<Snapshot[]>([]);
  let kinds = $state<DataKind[]>([...DATA_KINDS]);
  let passwords = $state<Record<DataKind, string>>({
    mail: "",
    files: "",
    contacts: "",
    calendar: ""
  });
  let imapHost = $state("");
  let imapPort = $state(993);
  let webdavUrl = $state("");
  let caldavUrl = $state("");
  let carddavUrl = $state("");
  let jobs = $state<RestoreJob[]>([]);
  let activeJob = $state<string | null>(null);
  let starting = $state(false);
  let batchInput: HTMLInputElement | undefined = $state();
  let error = $state<string | null>(null);

  const source = $derived($accounts.find((view) => view.account.id === sourceId) ?? null);
  const targetDiffers = $derived(
    Boolean(source && targetEmail.trim() && targetEmail.trim().toLowerCase() !== source.account.email.toLowerCase())
  );

  onMount(() => {
    void load();
    const timer = setInterval(() => void refreshJobs(), 2500);
    return () => clearInterval(timer);
  });

  async function load() {
    try {
      await api.listAccounts().then((list) => accounts.set(list));
      await refreshJobs();
      if (!sourceId && $accounts.length > 0) {
        sourceId = $accounts[0].account.id;
        await onSourceChange();
      }
    } catch (cause) {
      error = String(cause);
    }
  }

  async function refreshJobs() {
    try {
      jobs = await api.listRestoreJobs(50);
    } catch {
      /* ignore polling errors */
    }
  }

  async function onSourceChange() {
    if (!source) return;
    targetEmail = source.account.email;
    imapHost = source.account.imap.host;
    imapPort = source.account.imap.port;
    webdavUrl = source.account.webdav.url;
    caldavUrl = source.account.caldav.url;
    carddavUrl = source.account.carddav.url;
    snapshotId = "";
    try {
      snapshots = await api.listSnapshots(source.account.id);
    } catch {
      snapshots = [];
    }
  }

  function toggleKind(kind: DataKind) {
    if (kinds.includes(kind)) kinds = kinds.filter((item) => item !== kind);
    else kinds = [...kinds, kind];
  }

  async function start() {
    if (!source) return;
    if (kinds.length === 0) {
      toast("Выберите хотя бы один тип данных", "warning");
      return;
    }
    starting = true;
    error = null;
    try {
      const account = source.account;
      const request = {
        sourceAccountId: account.id,
        snapshotId: snapshotId || null,
        targetEmail: targetEmail.trim() || account.email,
        targetProvider: account.provider,
        targetImap: imapHost.trim()
          ? { ...account.imap, host: imapHost.trim(), port: Number(imapPort) || 993 }
          : null,
        targetWebdav: webdavUrl.trim()
          ? { ...account.webdav, url: webdavUrl.trim() }
          : null,
        targetCaldav: caldavUrl.trim() ? { url: caldavUrl.trim() } : null,
        targetCarddav: carddavUrl.trim() ? { url: carddavUrl.trim() } : null,
        kinds,
        secrets: {
          mail: passwords.mail || null,
          files: passwords.files || null,
          contacts: passwords.contacts || null,
          calendar: passwords.calendar || null
        }
      };
      const job = await api.startRestore(request);
      activeJob = job;
      toast($t("restore.started"), "success");
      await refreshJobs();
    } catch (cause) {
      error = String(cause);
      toast("Не удалось запустить восстановление", "error", String(cause));
    } finally {
      starting = false;
    }
  }

  async function onBatch(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    try {
      const jobsStarted = await api.startRestoreBatch(await file.text());
      toast(`Запущено заданий: ${jobsStarted.length}`, "success");
      await refreshJobs();
    } catch (cause) {
      toast("Пакетное восстановление не удалось", "error", String(cause));
    } finally {
      input.value = "";
    }
  }

  async function downloadBatchTemplate() {
    try {
      const path = await saveTextFile(
        "mailbackup-restore.csv",
        await api.exportRestoreTemplate(),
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

  async function stop(jobId: string) {
    try {
      await api.stopRestore(jobId);
      toast("Остановка восстановления запрошена", "warning");
    } catch (cause) {
      toast("Не удалось остановить", "error", String(cause));
    }
  }

  function jobProgress(job: RestoreJob) {
    const live = $restoreLive[job.id];
    if (live) return { current: live.current, total: live.total, message: live.message };
    return { current: job.doneItems + job.failedItems, total: job.totalItems, message: null };
  }
</script>

<div class="page-head">
  <div>
    <h1 class="page-title">{$t("restore.title")}</h1>
    <p class="page-subtitle">{$t("restore.subtitle")}</p>
  </div>
  <div class="page-actions">
    <button class="btn" type="button" onclick={() => batchInput?.click()}>
      <Icon name="download" size={15} /> {$t("restore.batch")}
    </button>
    <button class="btn" type="button" onclick={downloadBatchTemplate}>Шаблон</button>
    <input type="file" accept=".csv,.tsv,.txt" bind:this={batchInput} onchange={onBatch} style="display:none" />
    <button class="btn btn-primary" type="button" onclick={start} disabled={starting || !source}>
      <Icon name="restore" size={15} /> {$t("restore.start")}
    </button>
  </div>
</div>

{#if error}
  <div class="warning" style="margin-bottom:16px;white-space:pre-wrap">{error}</div>
{/if}

<div class="grid grid-2">
  <section class="card">
    <h2 class="card-title">{$t("restore.source")}</h2>
    <div class="field">
      <label for="source">{$t("dashboard.account")}</label>
      <AccountSelect
        accounts={$accounts}
        value={sourceId}
        onchange={(id) => {
          sourceId = id;
          void onSourceChange();
        }}
      />
    </div>
    <div class="field">
      <label for="snapshot">{$t("restore.snapshot")}</label>
      <select id="snapshot" class="select" bind:value={snapshotId}>
        <option value="">{$t("restore.current")}</option>
        {#each snapshots as snapshot}
          <option value={snapshot.id}>
            {formatDate(snapshot.createdAt)} · {snapshot.itemsCount} объектов
          </option>
        {/each}
      </select>
    </div>
    <div class="field">
      <div class="field-label">{$t("restore.kinds")}</div>
      <div class="toolbar">
        {#each DATA_KINDS as kind}
          <label class="check">
            <input type="checkbox" checked={kinds.includes(kind)} onchange={() => toggleKind(kind)} />
            <span>{kindLabel(kind, $locale)}</span>
          </label>
        {/each}
      </div>
    </div>
  </section>

  <section class="card">
    <h2 class="card-title">{$t("restore.target")}</h2>
    <div class="field">
      <label for="target-email">{$t("restore.target")}</label>
      <input id="target-email" class="input" bind:value={targetEmail} placeholder="тот же или другой ящик" />
      <div class="hint">{$t("restore.targetHint")}</div>
    </div>
    {#if targetDiffers}
      <div class="warning" style="margin-bottom:12px">
        Цель отличается от источника. Укажите пароли приложений для целевого сервера.
      </div>
    {/if}
    {#each DATA_KINDS as kind}
      <div class="field">
        <label for={`target-pw-${kind}`}>
          {$t("restore.passwordFor")}: {kindLabel(kind, $locale)}
        </label>
        <input
          id={`target-pw-${kind}`}
          class="input"
          type="password"
          bind:value={passwords[kind]}
          placeholder={targetDiffers ? "пароль приложения" : "по умолчанию — из хранилища"}
          autocomplete="new-password"
        />
      </div>
    {/each}
    <details>
      <summary class="hint" style="cursor:pointer">Дополнительные серверы цели</summary>
      <div class="field-row" style="margin-top:10px">
        <div class="field">
          <label for="target-imap">IMAP host</label>
          <input id="target-imap" class="input" bind:value={imapHost} />
        </div>
        <div class="field">
          <label for="target-imap-port">IMAP port</label>
          <input id="target-imap-port" class="input" type="number" bind:value={imapPort} />
        </div>
      </div>
      <div class="field">
        <label for="target-webdav">WebDAV URL</label>
        <input id="target-webdav" class="input" bind:value={webdavUrl} />
      </div>
      <div class="field-row">
        <div class="field">
          <label for="target-caldav">CalDAV URL</label>
          <input id="target-caldav" class="input" bind:value={caldavUrl} />
        </div>
        <div class="field">
          <label for="target-carddav">CardDAV URL</label>
          <input id="target-carddav" class="input" bind:value={carddavUrl} />
        </div>
      </div>
    </details>
  </section>
</div>

<h2 class="section-title" style="margin-top:24px">{$t("restore.job")}</h2>
{#if jobs.length === 0}
  <div class="empty">Заданий восстановления пока не было</div>
{:else}
  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th>{$t("restore.job")}</th>
          <th>{$t("restore.target")}</th>
          <th>{$t("history.status")}</th>
          <th>{$t("restore.progress")}</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each jobs as job (job.id)}
          {@const progress = jobProgress(job)}
          <tr>
            <td class="mono">{job.id.slice(0, 8)}</td>
            <td>{job.targetEmail}</td>
            <td><span class={runStatusClass(job.status)}>{$t(`run.${job.status}`)}</span></td>
            <td style="min-width:180px">
              <ProgressBar current={progress.current} total={progress.total} />
              <div class="subtle">{progress.current} / {progress.total} {progress.message ?? ""}</div>
            </td>
            <td>
              {#if job.status === "running"}
                <button class="btn btn-sm btn-danger" type="button" onclick={() => stop(job.id)}>
                  {$t("common.stop")}
                </button>
              {:else if job.error}
                <span class="subtle" title={job.error}>{job.error.slice(0, 60)}</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}
