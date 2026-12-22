<script lang="ts">
  import { onMount } from "svelte";
  import Modal from "../components/Modal.svelte";
  import AccountSelect from "../components/AccountSelect.svelte";
  import Icon from "../components/Icon.svelte";
  import { api, saveBase64File } from "../api";
  import { locale } from "../i18n";
  import { accounts, toast } from "../stores";
  import { formatBytes, formatDate, kindLabel } from "../format";
  import { decodeImapFolder } from "../imap";
  import {
    DATA_KINDS,
    type ArchiveFolderSummary,
    type ArchiveItemSummary,
    type ArchiveMessageDetail,
    type DataKind
  } from "../types";

  let accountId = $state<number | null>(null);
  let kind = $state<DataKind>("mail");
  let folders = $state<ArchiveFolderSummary[]>([]);
  let folder = $state("");
  let text = $state("");
  let subject = $state("");
  let from = $state("");
  let to = $state("");
  let dateFrom = $state("");
  let dateTo = $state("");
  let items = $state<ArchiveItemSummary[]>([]);
  let total = $state(0);
  let offset = $state(0);
  let limit = 50;
  let loading = $state(false);
  let error = $state<string | null>(null);
  let selected = $state<string[]>([]);
  let exportFormat = $state<"eml" | "mbox" | "vcf" | "ics" | "raw">("eml");
  let sort = $state("date_desc");
  let detail = $state<ArchiveMessageDetail | null>(null);
  let detailOpen = $state(false);
  let detailLoading = $state(false);

  const account = $derived($accounts.find((view) => view.account.id === accountId) ?? null);
  const selectedItems = $derived(items.filter((item) => selected.includes(item.remoteId)));

  function itemTitle(item: ArchiveItemSummary): string {
    const subjectText = item.subject?.trim();
    if (subjectText) return subjectText;
    const filename = item.relativePath.split("/").pop()?.trim();
    return filename || "Без темы";
  }

  onMount(() => {
    void loadAccounts();
  });

  async function loadAccounts() {
    try {
      if ($accounts.length === 0) {
        accounts.set(await api.listAccounts());
      }
      if (!accountId && $accounts.length > 0) {
        accountId = $accounts[0].account.id;
      }
      if (accountId) await loadFolders();
    } catch (cause) {
      error = String(cause);
    }
  }

  async function onAccountChange() {
    folder = "";
    selected = [];
    offset = 0;
    await loadFolders();
  }

  async function onKindChange() {
    folder = "";
    selected = [];
    offset = 0;
    await loadFolders();
  }

  async function loadFolders() {
    if (!accountId) return;
    try {
      folders = await api.archiveFolders(accountId, kind);
      await search(0);
    } catch (cause) {
      error = String(cause);
    }
  }

  async function search(nextOffset = 0) {
    if (!accountId) return;
    loading = true;
    error = null;
    try {
      const page = await api.archiveSearch({
        accountId,
        kind,
        folder: folder || null,
        text: text.trim() || null,
        subject: subject.trim() || null,
        from: from.trim() || null,
        to: to.trim() || null,
        dateFrom: dateFrom || null,
        dateTo: dateTo ? `${dateTo}T23:59:59Z` : null,
        sort,
        limit,
        offset: nextOffset
      });
      items = page.items;
      total = page.total;
      offset = nextOffset;
    } catch (cause) {
      error = String(cause);
    } finally {
      loading = false;
    }
  }

  function pickFolder(value: string) {
    folder = value;
    selected = [];
    void search(0);
  }

  function toggle(remoteId: string) {
    selected = selected.includes(remoteId)
      ? selected.filter((id) => id !== remoteId)
      : [...selected, remoteId];
  }

  function toggleAll() {
    selected = selected.length === items.length ? [] : items.map((item) => item.remoteId);
  }

  function clearFilters() {
    text = "";
    subject = "";
    from = "";
    to = "";
    dateFrom = "";
    dateTo = "";
    folder = "";
    void search(0);
  }

  async function openDetail(item: ArchiveItemSummary) {
    detailOpen = true;
    detail = null;
    if (item.kind !== "mail") {
      detail = {
        item,
        subject: item.subject,
        from: item.from,
        to: item.to,
        date: item.sentAt,
        text: null,
        html: null,
        attachments: []
      };
      return;
    }
    detailLoading = true;
    try {
      if (!accountId) return;
      detail = await api.archiveMessage(accountId, item.remoteId);
    } catch (cause) {
      toast("Не удалось открыть письмо", "error", String(cause));
      detailOpen = false;
    } finally {
      detailLoading = false;
    }
  }

  function extensionOf(name: string): string {
    const dot = name.lastIndexOf(".");
    return dot >= 0 ? name.slice(dot + 1).toLowerCase() : "";
  }

  function exportFilter(format: string): { name: string; extensions: string[] } {
    switch (format) {
      case "eml":
        return { name: "Письмо EML", extensions: ["eml"] };
      case "mbox":
        return { name: "Почтовый архив MBOX", extensions: ["mbox"] };
      case "vcf":
        return { name: "Контакты VCF", extensions: ["vcf"] };
      case "ics":
        return { name: "Календарь ICS", extensions: ["ics"] };
      default:
        return { name: "Файл", extensions: [] };
    }
  }

  async function exportSelected() {
    if (!accountId || selected.length === 0) {
      toast("Выберите хотя бы один объект", "warning");
      return;
    }
    try {
      const result = await api.archiveExport({
        accountId,
        remoteIds: selected,
        format: exportFormat
      });
      const filter =
        exportFormat === "raw"
          ? {
              name: "Файл",
              extensions: [extensionOf(result.filename) || "bin"]
            }
          : exportFilter(exportFormat);
      const path = await saveBase64File(
        result.filename,
        result.mime,
        result.base64,
        filter.name,
        filter.extensions
      );
      if (path) toast(`Файл сохранён: ${path}`, "success");
    } catch (cause) {
      toast("Не удалось экспортировать", "error", String(cause));
    }
  }

  async function downloadAttachment(index: number, name: string) {
    if (!accountId || !detail) return;
    try {
      const value = await api.archiveAttachment(accountId, detail.item.remoteId, index);
      const contentType =
        detail.attachments.find((attachment) => attachment.index === index)?.contentType ??
        "application/octet-stream";
      const extension = extensionOf(name);
      const path = await saveBase64File(
        name,
        contentType,
        value,
        "Вложение",
        extension ? [extension] : []
      );
      if (path) toast(`Файл сохранён: ${path}`, "success");
    } catch (cause) {
      toast("Не удалось скачать вложение", "error", String(cause));
    }
  }

  async function downloadRaw() {
    if (!accountId || !detail) return;
    try {
      const result = await api.archiveExport({
        accountId,
        remoteIds: [detail.item.remoteId],
        format: "raw"
      });
      const extension = extensionOf(result.filename);
      const path = await saveBase64File(
        result.filename,
        result.mime,
        result.base64,
        "Файл",
        extension ? [extension] : []
      );
      if (path) toast(`Файл сохранён: ${path}`, "success");
    } catch (cause) {
      toast("Не удалось сохранить файл", "error", String(cause));
    }
  }

  async function setLegalHold(hold: boolean) {
    if (!accountId || selected.length === 0) {
      toast("Выберите хотя бы один объект", "warning");
      return;
    }
    try {
      const count = await api.archiveSetLegalHold(accountId, selected, hold);
      items = items.map((item) =>
        selected.includes(item.remoteId) ? { ...item, legalHold: hold } : item
      );
      toast(hold ? `Юридическое удержание включено: ${count}` : `Удержание снято: ${count}`, "success");
    } catch (cause) {
      toast("Не удалось изменить юридическое удержание", "error", String(cause));
    }
  }

  async function restoreSelected() {    if (!accountId || !account) return;
    if (selected.length === 0) {
      toast("Выберите хотя бы один объект", "warning");
      return;
    }
    if (!window.confirm(`Восстановить выбранные объекты (${selected.length}) в ${account.account.email}?`)) {
      return;
    }
    try {
      const kinds = Array.from(new Set(selectedItems.map((item) => item.kind))) as DataKind[];
      await api.startRestore({
        sourceAccountId: accountId,
        targetEmail: account.account.email,
        targetProvider: account.account.provider,
        remoteIds: selected,
        kinds,
        secrets: {}
      });
      toast("Выборочное восстановление запущено", "success");
      window.location.hash = "#/restore";
    } catch (cause) {
      toast("Не удалось запустить восстановление", "error", String(cause));
    }
  }

  async function reindex() {
    if (!accountId) return;
    try {
      const count = await api.archiveReindex(accountId);
      toast(`Проиндексировано объектов: ${count}`, "success");
      await search(0);
    } catch (cause) {
      toast("Не удалось переиндексировать архив", "error", String(cause));
    }
  }
</script>

<div class="page-head">
  <div>
    <h1 class="page-title">Архив</h1>
    <p class="page-subtitle">Просмотр, поиск и выборочное восстановление сохранённых данных</p>
  </div>
  <div class="page-actions">
    <button class="btn" type="button" onclick={reindex} disabled={!accountId}>
      <Icon name="refresh" size={15} /> Переиндексировать
    </button>
    <button class="btn" type="button" onclick={() => setLegalHold(true)} disabled={selected.length === 0}>
      Юр. удержание
    </button>
    <button class="btn btn-ghost" type="button" onclick={() => setLegalHold(false)} disabled={selected.length === 0}>
      Снять удержание
    </button>
    <button class="btn btn-primary" type="button" onclick={restoreSelected} disabled={selected.length === 0}>
      <Icon name="restore" size={15} /> Восстановить выбранные
    </button>
  </div>
</div>

{#if error}
  <div class="warning" style="margin-bottom:16px;white-space:pre-wrap">{error}</div>
{/if}

<section class="card" style="margin-bottom:16px">
  <div class="archive-filters">
    <div class="field">
      <label for="archive-account">Ящик</label>
      <AccountSelect
        accounts={$accounts}
        value={accountId}
        onchange={(id) => {
          accountId = id;
          void onAccountChange();
        }}
      />
    </div>
    <div class="field">
      <label for="archive-kind">Тип</label>
      <select id="archive-kind" class="select" bind:value={kind} onchange={onKindChange}>
        {#each DATA_KINDS as value}
          <option value={value}>{kindLabel(value, "ru")}</option>
        {/each}
      </select>
    </div>
    <label class="field archive-search-field">
      <span class="field-label">Поиск</span>
      <input class="input" bind:value={text} placeholder="Тема, отправитель, получатель, текст письма" onkeydown={(e) => e.key === "Enter" && search(0)} />
    </label>
    <button class="btn btn-primary" type="button" onclick={() => search(0)} disabled={loading}>
      Найти
    </button>
  </div>
  <div class="archive-filters archive-filters-secondary">
    <label class="field"><span class="field-label">Тема</span><input class="input" bind:value={subject} /></label>
    <label class="field"><span class="field-label">От</span><input class="input" bind:value={from} /></label>
    <label class="field"><span class="field-label">Кому</span><input class="input" bind:value={to} /></label>
    <label class="field"><span class="field-label">С даты</span><input class="input" type="date" bind:value={dateFrom} /></label>
    <label class="field"><span class="field-label">По дату</span><input class="input" type="date" bind:value={dateTo} /></label>
    <button class="btn btn-ghost" type="button" onclick={clearFilters}>Сбросить</button>
  </div>
</section>

<div class="archive-layout">
  <aside class="card archive-folders">
    <h2 class="card-title">Папки</h2>
    <button class="folder-row" class:active={!folder} type="button" onclick={() => pickFolder("")}>
      <span>Все</span><span>{total}</span>
    </button>
    {#each folders as entry}
      <button class="folder-row" class:active={folder === entry.scope} type="button" onclick={() => pickFolder(entry.scope)}>
        <span class="folder-name" title={decodeImapFolder(entry.scope)}>{decodeImapFolder(entry.scope)}</span>
        <span class="folder-meta">{entry.count} · {formatBytes(entry.bytes, $locale)}</span>
      </button>
    {/each}
    {#if folders.length === 0}
      <div class="empty">Нет папок</div>
    {/if}
  </aside>

  <section class="card archive-list">
    <div class="toolbar archive-toolbar">
      <div class="muted">Найдено: <strong>{total}</strong></div>
      <div class="toolbar">
        <select class="select" bind:value={sort} onchange={() => search(0)} title="Сортировка">
          <option value="date_desc">Дата: новые сверху</option>
          <option value="date_asc">Дата: старые сверху</option>
          <option value="size_desc">Размер: больше сверху</option>
          <option value="size_asc">Размер: меньше сверху</option>
          <option value="subject_asc">Тема: А–Я</option>
          <option value="subject_desc">Тема: Я–А</option>
          <option value="sender_asc">Отправитель: А–Я</option>
          <option value="sender_desc">Отправитель: Я–А</option>
        </select>
        <select class="select" bind:value={exportFormat} title="Формат экспорта">
          <option value="eml">EML (одно письмо)</option>
          <option value="mbox">MBOX (письма)</option>
          <option value="vcf">VCF (контакты)</option>
          <option value="ics">ICS (календарь)</option>
          <option value="raw">Файл как есть</option>
        </select>
        <button class="btn" type="button" onclick={exportSelected} disabled={selected.length === 0}>
          <Icon name="download" size={15} /> Экспорт ({selected.length})
        </button>
      </div>
    </div>

    <div class="table-wrap">
      <table class="table archive-table">
        <thead>
          <tr>
            <th><input type="checkbox" checked={selected.length === items.length && items.length > 0} onchange={toggleAll} aria-label="Выбрать все" /></th>
            <th>Тема / файл</th>
            <th>От</th>
            <th>Кому</th>
            <th>Дата</th>
            <th>Размер</th>
            <th>Папка</th>
          </tr>
        </thead>
        <tbody>
          {#each items as item (item.remoteId)}
            <tr>
              <td><input type="checkbox" checked={selected.includes(item.remoteId)} onchange={() => toggle(item.remoteId)} aria-label="Выбрать" /></td>
              <td>
                <button class="link-button" type="button" onclick={() => openDetail(item)}>
                  {itemTitle(item)}
                </button>
                {#if item.hasAttachments}<span class="badge" style="margin-left:6px">вложение</span>{/if}
                {#if item.legalHold}<span class="badge badge-warning" style="margin-left:6px">legal hold</span>{/if}
                {#if item.preview}<div class="archive-preview">{item.preview}</div>{/if}
              </td>
              <td class="subtle">{item.from ?? "—"}</td>
              <td class="subtle">{item.to ?? "—"}</td>
              <td class="subtle">{formatDate(item.sentAt)}</td>
              <td>{formatBytes(item.sizeBytes, $locale)}</td>
              <td class="subtle" title={decodeImapFolder(item.scope)}>{decodeImapFolder(item.scope)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if !loading && items.length === 0}
        <div class="empty">Ничего не найдено</div>
      {/if}
      {#if loading}
        <div class="empty">Загрузка…</div>
      {/if}
    </div>

    <div class="toolbar archive-pager">
      <button class="btn btn-ghost" type="button" disabled={offset === 0} onclick={() => search(Math.max(0, offset - limit))}>Назад</button>
      <span class="muted">{offset + 1}–{Math.min(offset + items.length, total)} из {total}</span>
      <button class="btn btn-ghost" type="button" disabled={offset + items.length >= total} onclick={() => search(offset + limit)}>Вперёд</button>
    </div>
  </section>
</div>

<Modal open={detailOpen} title={detail ? itemTitle(detail.item) : "Объект архива"} wide onclose={() => (detailOpen = false)}>
  {#if detailLoading}
    <div class="empty">Загрузка…</div>
  {:else if detail}
    <div class="archive-detail-meta">
      <div><strong>От:</strong> {detail.from ?? "—"}</div>
      <div><strong>Кому:</strong> {detail.to ?? "—"}</div>
      <div><strong>Дата:</strong> {formatDate(detail.date ?? detail.item.sentAt)}</div>
      <div><strong>Папка:</strong> {decodeImapFolder(detail.item.scope)}</div>
      {#if detail.item.legalHold}<div><strong>Юридическое удержание:</strong> включено</div>{/if}
    </div>
    {#if detail.text}
      <pre class="archive-body">{detail.text}</pre>
    {:else if detail.html}
      <div class="warning">Письмо содержит только HTML-тело; показывается текстовая версия недоступна. Скачайте EML, чтобы открыть его в почтовом клиенте.</div>
    {:else}
      <div class="empty">Тело письма пустое или не распознано</div>
    {/if}
    {#if detail.attachments.length > 0}
      <h3 class="card-title" style="margin-top:16px">Вложения</h3>
      <div class="archive-attachments">
        {#each detail.attachments as attachment}
          <div class="archive-attachment">
            <div>
              <div>{attachment.name}</div>
              <div class="subtle">{attachment.contentType} · {formatBytes(attachment.size, $locale)}</div>
            </div>
            <button class="btn btn-ghost" type="button" onclick={() => downloadAttachment(attachment.index, attachment.name)}>
              <Icon name="download" size={14} /> Скачать
            </button>
          </div>
        {/each}
      </div>
    {/if}
    <div class="toolbar" style="margin-top:16px">
      <button class="btn" type="button" onclick={downloadRaw}>
        <Icon name="download" size={15} /> Скачать файл
      </button>
      <button class="btn" type="button" onclick={() => { selected = [detail!.item.remoteId]; detailOpen = false; }}>
        Выбрать для экспорта
      </button>
    </div>
  {/if}
</Modal>

<style>
  .archive-filters {
    display: flex;
    align-items: flex-end;
    gap: 12px;
    flex-wrap: wrap;
  }
  .archive-filters .field {
    margin: 0;
    min-width: 150px;
  }
  .archive-search-field {
    flex: 1;
    min-width: 280px !important;
  }
  .archive-filters-secondary {
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
  .archive-filters-secondary .field {
    min-width: 130px;
  }
  .archive-layout {
    display: grid;
    grid-template-columns: 230px minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }
  .archive-folders {
    padding: 12px;
    max-height: calc(100vh - 260px);
    overflow: auto;
  }
  .folder-row {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 8px 10px;
    border: 1px solid transparent;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    text-align: left;
  }
  .folder-row:hover,
  .folder-row.active {
    background: var(--panel-2);
    border-color: var(--border);
    color: var(--text);
  }
  .folder-name {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .folder-meta {
    font-size: 11px;
  }
  .archive-list {
    min-width: 0;
  }
  .archive-toolbar,
  .archive-pager {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
  }
  .archive-toolbar {
    padding: 12px 16px;
    border-bottom: 1px solid var(--border);
  }
  .archive-toolbar .toolbar {
    flex-wrap: nowrap;
    justify-content: flex-end;
  }
  .archive-toolbar select {
    min-width: 150px;
  }
  .archive-pager {
    padding: 12px 16px;
    border-top: 1px solid var(--border);
  }
  .archive-table td {
    max-width: 280px;
  }
  .link-button {
    border: 0;
    padding: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .link-button:hover {
    color: var(--accent);
    text-decoration: underline;
  }
  .archive-preview {
    color: var(--muted);
    font-size: 11px;
    margin-top: 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .archive-detail-meta {
    display: grid;
    gap: 4px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border);
  }
  .archive-body {
    margin: 12px 0 0;
    max-height: 50vh;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    font: inherit;
    background: var(--panel-2);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px;
  }
  .archive-attachments {
    display: grid;
    gap: 8px;
  }
  .archive-attachment {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  @media (max-width: 1100px) {
    .archive-layout {
      grid-template-columns: 1fr;
    }
    .archive-folders {
      max-height: 220px;
    }
  }
</style>
