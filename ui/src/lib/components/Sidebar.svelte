<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { appInfo } from "../stores";
  import { t } from "../i18n";
  import Icon from "./Icon.svelte";

  let { route }: { route: string } = $props();
  const githubUrl = "https://github.com/joker58/mailbackup-rust";

  const items = [
    { id: "dashboard", key: "nav.dashboard", icon: "dashboard" },
    { id: "accounts", key: "nav.accounts", icon: "accounts" },
    { id: "archive", key: "nav.archive", icon: "folder" },
    { id: "history", key: "nav.history", icon: "history" },
    { id: "restore", key: "nav.restore", icon: "restore" },
    { id: "verify", key: "nav.verify", icon: "verify" },
    { id: "settings", key: "nav.settings", icon: "settings" }
  ];
</script>

<aside class="sidebar">
  <div class="brand">
    <div class="brand-mark">
      <svg width="22" height="22" viewBox="0 0 24 24" fill="none" aria-hidden="true">
        <rect x="2.5" y="5" width="19" height="14" rx="3" stroke="white" stroke-width="1.8" />
        <path d="M3.5 7.5L12 13l8.5-5.5" stroke="white" stroke-width="1.8" stroke-linecap="round" />
      </svg>
    </div>
    <div class="brand-text">
      <div class="brand-title">MailBackup</div>
      <div class="brand-sub">Rust · v{$appInfo?.version ?? "0.1.0"}</div>
    </div>
  </div>

  <nav class="nav">
    {#each items as item}
      <a href={`#/${item.id}`} class:active={route === item.id}>
        <Icon name={item.icon} />
        <span>{$t(item.key)}</span>
      </a>
    {/each}
  </nav>

  <div class="sidebar-footer">
    <div>{$t("app.tagline")}</div>
    <button
      class="github-link"
      type="button"
      title={githubUrl}
      onclick={() => void openUrl(githubUrl)}
    >
      <Icon name="github" size={14} />
      <span>GitHub</span>
    </button>
  </div>
</aside>
