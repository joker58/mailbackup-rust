<script lang="ts">
  import type { AccountView } from "../types";

  let {
    accounts,
    value = null,
    allowAll = false,
    placeholder = "Выберите ящик",
    onchange
  }: {
    accounts: AccountView[];
    value?: number | null;
    allowAll?: boolean;
    placeholder?: string;
    onchange: (id: number | null) => void;
  } = $props();

  let open = $state(false);
  let query = $state("");
  let root: HTMLDivElement | null = $state(null);
  let search: HTMLInputElement | null = $state(null);
  const selected = $derived(accounts.find((view) => view.account.id === value) ?? null);
  const filtered = $derived(
    accounts
      .filter((view) => {
        const needle = query.trim().toLowerCase();
        if (!needle) return true;
        return (
          view.account.email.toLowerCase().includes(needle) ||
          view.account.displayName?.toLowerCase().includes(needle) ||
          view.account.provider.toLowerCase().includes(needle)
        );
      })
      .slice(0, 300)
  );

  $effect(() => {
    if (open) {
      queueMicrotask(() => search?.focus());
    }
  });

  function toggle() {
    open = !open;
    query = "";
  }

  function choose(id: number | null) {
    onchange(id);
    open = false;
    query = "";
  }
</script>

<svelte:window
  onmousedown={(event) => {
    if (open && root && !root.contains(event.target as Node)) open = false;
  }}
  onkeydown={(event) => {
    if (open && event.key === "Escape") open = false;
  }}
/>

<div class="account-picker" bind:this={root}>
  <button class="input account-trigger" type="button" onclick={toggle} title={selected?.account.email ?? placeholder}>
    <span class="account-trigger-text">
      {selected?.account.email ?? (allowAll ? "Все ящики" : placeholder)}
    </span>
    <span class="account-chevron">▾</span>
  </button>
  {#if open}
    <div class="account-popover">
      <input
        class="input account-search"
        bind:this={search}
        bind:value={query}
        placeholder="Поиск по email, имени или провайдеру…"
      />
      <div class="account-options">
        {#if allowAll}
          <button class="account-option" type="button" onclick={() => choose(null)}>
            <span>Все ящики</span>
          </button>
        {/if}
        {#each filtered as view (view.account.id)}
          <button
            class="account-option"
            class:active={value === view.account.id}
            type="button"
            onclick={() => choose(view.account.id)}
          >
            <span class="account-email">{view.account.email}</span>
            <span class="account-provider">{view.account.provider}</span>
          </button>
        {/each}
        {#if filtered.length === 0}
          <div class="account-empty">Ничего не найдено</div>
        {:else if accounts.length > 300 && filtered.length === 300}
          <div class="account-empty">Показаны первые 300 — уточните запрос</div>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .account-picker {
    position: relative;
    min-width: 220px;
  }
  .account-trigger {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
    cursor: pointer;
  }
  .account-trigger-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .account-chevron {
    color: var(--muted);
  }
  .account-popover {
    position: absolute;
    z-index: 30;
    left: 0;
    right: 0;
    top: calc(100% + 4px);
    min-width: 320px;
    padding: 8px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: 0 14px 40px rgb(0 0 0 / 0.35);
  }
  .account-search {
    width: 100%;
    margin-bottom: 6px;
  }
  .account-options {
    max-height: 300px;
    overflow: auto;
    display: grid;
    gap: 2px;
  }
  .account-option {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 7px 9px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .account-option:hover,
  .account-option.active {
    background: var(--panel-2);
  }
  .account-email {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .account-provider {
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
  }
  .account-empty {
    padding: 8px;
    color: var(--muted);
    font-size: 12px;
  }
</style>
