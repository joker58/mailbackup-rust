<script lang="ts">
  import type {
    AccountDraft,
    AccountView,
    FilesMode,
    ImapAuth,
    Provider,
    TlsMode
  } from "../types";
  import { defaultCarddav, defaultCaldav, defaultImap, defaultWebdav, PROVIDERS } from "../types";
  import { api } from "../api";
  import { t } from "../i18n";
  import { toast } from "../stores";
  import Modal from "./Modal.svelte";

  let {
    open = false,
    account = null,
    onclose,
    onsaved
  }: {
    open?: boolean;
    account?: AccountView | null;
    onclose: () => void;
    onsaved: () => void;
  } = $props();

  let email = $state("");
  let displayName = $state("");
  let provider = $state<Provider>("yandex");
  let enabled = $state(true);
  let imapHost = $state("");
  let imapPort = $state(993);
  let imapSecurity = $state<TlsMode>("implicit");
  let imapUsername = $state("");
  let imapAuth = $state<ImapAuth>("password");
  let webdavUrl = $state("");
  let webdavUsername = $state("");
  let filesMode = $state<FilesMode>("web_dav");
  let caldavUrl = $state("");
  let carddavUrl = $state("");
  let mailPassword = $state("");
  let filesPassword = $state("");
  let contactsPassword = $state("");
  let calendarPassword = $state("");
  let saving = $state(false);
  let oauthBusy = $state(false);
  let error = $state<string | null>(null);

  const isEdit = $derived(Boolean(account));

  const selectedPreset = $derived(PROVIDERS.find((item) => item.id === provider) ?? null);
  const oauthConnected = $derived(
    imapAuth === "oauth2" &&
      Boolean(account?.secrets.mail) &&
      account?.account.imap.auth === "oauth2"
  );

  $effect(() => {
    if (!open) return;
    const value = account?.account;
    // Deliberately use a local: reading `provider` here would make the effect
    // re-run on every dropdown change and immediately reset the selection.
    const selectedProvider = value?.provider ?? "yandex";
    email = value?.email ?? "";
    displayName = value?.displayName ?? "";
    provider = selectedProvider;
    enabled = value?.enabled ?? true;
    imapHost = value?.imap.host ?? defaultImap(selectedProvider).host;
    imapPort = value?.imap.port ?? 993;
    imapSecurity = value?.imap.security ?? "implicit";
    imapUsername = value?.imap.username ?? "";
    imapAuth = value?.imap.auth ?? (selectedProvider === "gmail" ? "oauth2" : "password");
    webdavUrl = value?.webdav.url ?? defaultWebdav(selectedProvider).url;
    webdavUsername = value?.webdav.username ?? "";
    filesMode = value?.filesMode ?? "web_dav";
    caldavUrl = value?.caldav.url ?? defaultCaldav(selectedProvider).url;
    carddavUrl = value?.carddav.url ?? defaultCarddav(selectedProvider).url;
    mailPassword = "";
    filesPassword = "";
    contactsPassword = "";
    calendarPassword = "";
    error = null;
  });

  function changeProvider(event?: Event) {
    const next =
      event?.currentTarget instanceof HTMLSelectElement
        ? (event.currentTarget.value as Provider)
        : provider;
    provider = next;
    const imap = defaultImap(next);
    imapHost = imap.host;
    imapPort = imap.port;
    imapSecurity = imap.security;
    imapAuth = imap.auth;
    webdavUrl = defaultWebdav(next).url;
    caldavUrl = defaultCaldav(next).url;
    carddavUrl = defaultCarddav(next).url;
  }

  function buildDraft(): AccountDraft {
    const oauth = imapAuth === "oauth2";
    return {
      email: email.trim(),
      displayName: displayName.trim() || null,
      provider,
      enabled,
      imap: {
        host: imapHost.trim(),
        port: Number(imapPort) || 993,
        security: imapSecurity,
        username: imapUsername.trim() || null,
        auth: imapAuth
      },
      webdav: {
        url: webdavUrl.trim(),
        username: webdavUsername.trim() || null
      },
      filesMode,
      caldav: { url: caldavUrl.trim() },
      carddav: { url: carddavUrl.trim() },
      secrets: isEdit
        ? {}
        : {
            mail: oauth ? null : mailPassword || null,
            files: filesPassword || null,
            contacts: contactsPassword || null,
            calendar: calendarPassword || null
          }
    };
  }

  async function connectGoogle(savedId: number) {
    oauthBusy = true;
    try {
      await api.connectGmailOAuth(savedId);
    } finally {
      oauthBusy = false;
    }
  }

  async function save() {
    error = null;
    if (!email.trim() || !email.includes("@")) {
      error = "Укажите корректный адрес электронной почты";
      return;
    }
    saving = true;
    try {
      const saved = await api.saveAccount(buildDraft());
      const needsOAuth =
        imapAuth === "oauth2" &&
        (!account || !account.secrets.mail || account.account.imap.auth !== "oauth2");
      if (needsOAuth) {
        await connectGoogle(saved.account.id);
        toast($t("accountForm.oauthSuccess"), "success");
      } else {
        toast(isEdit ? "Ящик обновлён" : "Ящик добавлен", "success");
      }
      onsaved();
      onclose();
    } catch (cause) {
      error = String(cause);
    } finally {
      saving = false;
    }
  }

  async function connectGoogleNow() {
    error = null;
    if (!email.trim() || !email.includes("@")) {
      error = "Укажите корректный адрес электронной почты";
      return;
    }
    saving = true;
    try {
      const saved = await api.saveAccount(buildDraft());
      await connectGoogle(saved.account.id);
      toast($t("accountForm.oauthSuccess"), "success");
      onsaved();
      onclose();
    } catch (cause) {
      error = String(cause);
    } finally {
      saving = false;
    }
  }
</script>

<Modal {open} title={isEdit ? "Редактирование ящика" : "Новый ящик"} wide onclose={onclose}>
  <div class="field">
    <label for="account-email">Адрес электронной почты</label>
    <input id="account-email" class="input" bind:value={email} disabled={isEdit} placeholder="user@yandex.ru" />
    {#if isEdit}
      <div class="hint">Адрес нельзя изменить. Для смены адреса создайте новый ящик.</div>
    {/if}
  </div>

  <div class="field-row">
    <div class="field">
      <label for="account-name">Отображаемое имя</label>
      <input id="account-name" class="input" bind:value={displayName} placeholder="Личный ящик" />
    </div>
    <div class="field">
      <label for="account-provider">Провайдер / сервис</label>
      <select id="account-provider" class="select" bind:value={provider} onchange={changeProvider}>
        {#each [
          { key: "global", label: "International" },
          { key: "russia", label: "Россия" },
          { key: "germany", label: "Deutschland" },
          { key: "portugal", label: "Portugal" },
          { key: "spain", label: "España" }
        ] as group}
          <optgroup label={group.label}>
            {#each PROVIDERS.filter((item) => item.region === group.key) as item}
              <option value={item.id}>{item.name}</option>
            {/each}
          </optgroup>
        {/each}
      </select>
      {#if selectedPreset && selectedPreset.auth}
        <div class="hint">{selectedPreset.auth}</div>
      {/if}
    </div>
  </div>

  <label class="check" style="margin-bottom:14px">
    <input type="checkbox" bind:checked={enabled} />
    <span>Включён</span>
  </label>

  <div class="warning" style="margin-bottom:14px">
    Для Яндекса и Mail.ru нужны пароли приложений, а не основной пароль. Включите IMAP в настройках
    ящика. Пустое поле пароля означает, что этот тип данных не будет копироваться.
  </div>

  <section class="account-group">
    <h2 class="section-title">Почта (IMAP)</h2>
    <div class="field-row">
      <div class="field">
        <label for="imap-host">Сервер</label>
        <input id="imap-host" class="input" bind:value={imapHost} placeholder="imap.yandex.ru" />
      </div>
      <div class="field">
        <label for="imap-port">Порт</label>
        <input id="imap-port" class="input" type="number" bind:value={imapPort} />
      </div>
    </div>
    <div class="field-row">
      <div class="field">
        <label for="imap-security">Шифрование</label>
        <select id="imap-security" class="select" bind:value={imapSecurity}>
          <option value="implicit">SSL/TLS (993)</option>
          <option value="start_tls">STARTTLS (143)</option>
          <option value="plain">Без шифрования (не рекомендуется)</option>
        </select>
      </div>
      <div class="field">
        <label for="imap-auth">{$t("accountForm.imapAuth")}</label>
        <select id="imap-auth" class="select" bind:value={imapAuth}>
          <option value="password">{$t("accountForm.authPassword")}</option>
          {#if provider === "gmail"}
            <option value="oauth2">{$t("accountForm.authOAuth")}</option>
          {/if}
        </select>
      </div>
    </div>
    {#if imapAuth === "oauth2"}
      <div class="field-row">
        <div class="field">
          <label for="imap-username">Логин (если не совпадает с адресом)</label>
          <input id="imap-username" class="input" bind:value={imapUsername} />
        </div>
        <div class="field">
          <label for="google-oauth-button">Google</label>
          <button
            id="google-oauth-button"
            class="btn"
            type="button"
            onclick={connectGoogleNow}
            disabled={saving}
          >
            {oauthConnected ? $t("accountForm.oauthReconnect") : $t("accountForm.oauthConnect")}
          </button>
          <div class="hint">
            {oauthConnected ? $t("accountForm.oauthConnected") : $t("accountForm.oauthNotConnected")}
          </div>
        </div>
      </div>
      <div class="hint" style="margin-bottom:12px">{$t("accountForm.oauthHint")}</div>
    {:else}
      <div class="field-row">
        <div class="field">
          <label for="imap-username">Логин (если не совпадает с адресом)</label>
          <input id="imap-username" class="input" bind:value={imapUsername} />
        </div>
        {#if !isEdit}
          <div class="field">
            <label for="pw-mail">Пароль почты</label>
            <input id="pw-mail" class="input" type="password" bind:value={mailPassword} autocomplete="new-password" />
          </div>
        {/if}
      </div>
      {#if isEdit}
        <div class="hint" style="margin-bottom:12px">
          Пароль почты хранится в защищённом хранилище и меняется в разделе «Ящики» → «Пароли».
        </div>
      {/if}
    {/if}
  </section>

  <section class="account-group">
    <h2 class="section-title">Файлы</h2>
    <div class="field-row">
      <div class="field">
        <label for="files-mode">Режим</label>
        <select id="files-mode" class="select" bind:value={filesMode}>
          <option value="web_dav">WebDAV</option>
          <option value="yandex_rest">Яндекс.Диск REST (OAuth)</option>
        </select>
      </div>
      <div class="field">
        <label for="webdav-url">WebDAV URL</label>
        <input id="webdav-url" class="input" bind:value={webdavUrl} placeholder="https://webdav.yandex.ru/" />
      </div>
    </div>
    <div class="field-row">
      <div class="field">
        <label for="webdav-user">Логин WebDAV</label>
        <input id="webdav-user" class="input" bind:value={webdavUsername} placeholder="по умолчанию — адрес почты" />
      </div>
      {#if !isEdit}
        <div class="field">
          <label for="pw-files">Пароль файлов</label>
          <input id="pw-files" class="input" type="password" bind:value={filesPassword} autocomplete="new-password" />
        </div>
      {/if}
    </div>
  </section>

  <section class="account-group">
    <h2 class="section-title">Контакты (CardDAV)</h2>
    <div class="field-row">
      <div class="field">
        <label for="carddav-url">CardDAV URL</label>
        <input
          id="carddav-url"
          class="input"
          bind:value={carddavUrl}
          placeholder="https://carddav.yandex.ru/"
        />
        {#if provider === "mailru"}
          <div class="subtle" style="margin-top:5px">
            Для контактов Mail.ru создайте отдельный пароль приложения с типом
            CardDAV (нужен привязанный телефон) и укажите его в поле «Пароль
            контактов». Адрес сервера: https://carddav.mail.ru/.
          </div>
        {/if}
      </div>
      {#if !isEdit}
        <div class="field">
          <label for="pw-contacts">Пароль контактов</label>
          <input id="pw-contacts" class="input" type="password" bind:value={contactsPassword} autocomplete="new-password" />
        </div>
      {/if}
    </div>
  </section>

  <section class="account-group">
    <h2 class="section-title">Календарь (CalDAV)</h2>
    <div class="field-row">
      <div class="field">
        <label for="caldav-url">CalDAV URL</label>
        <input id="caldav-url" class="input" bind:value={caldavUrl} placeholder="https://caldav.yandex.ru/" />
      </div>
      {#if !isEdit}
        <div class="field">
          <label for="pw-calendar">Пароль календаря</label>
          <input id="pw-calendar" class="input" type="password" bind:value={calendarPassword} autocomplete="new-password" />
        </div>
      {/if}
    </div>
  </section>

  {#if error}
    <div class="error-text" style="margin-top:10px">{error}</div>
  {/if}

  {#snippet footer()}
    <button class="btn" type="button" onclick={onclose} disabled={saving}>Отмена</button>
    <button class="btn btn-primary" type="button" onclick={save} disabled={saving}>
      {oauthBusy ? $t("accountForm.oauthWaiting") : saving ? "Сохранение…" : "Сохранить"}
    </button>
  {/snippet}
</Modal>

<style>
  .account-group {
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 14px 14px 2px;
    margin: 0 0 14px;
  }
  .account-group .section-title {
    font-size: 14px;
    margin: 0 0 12px;
  }
</style>
