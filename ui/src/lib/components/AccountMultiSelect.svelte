<script lang="ts">
  import type { AccountView } from "../types";

  let {
    accounts,
    values = [],
    placeholder = "Выберите ящики",
    onchange
  }: {
    accounts: AccountView[];
    values?: number[];
    placeholder?: string;
    onchange: (ids: number[]) => void;
  } = $props();

  let open = $state(false);
  let query = $state("");
  let root: HTMLDivElement | null = $state(null);
  let search: HTMLInputElement | null = $state(null);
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
    if (open) queueMicrotask(() => search?.focus());
  });

  function toggle(id: number) {
    onchange(
      values.includes(id) ? values.filter((value) => value !== id) : [...values, id]
    );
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
  <button class="input account-trigger" type="button" onclick={() => (open = !open)}>
    <span class="account-trigger-text">
      {values.length > 0 ? `Выбрано ящиков: ${values.length}` : placeholder}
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
        {#each filtered as view (view.account.id)}
          <label class="account-option">
            <input
              type="checkbox"
              checked={values.includes(view.account.id)}
              onchange={() => toggle(view.account.id)}
            />
            <span class="account-email">{view.account.email}</span>
            <span class="account-provider">{view.account.provider}</span>
          </label>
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
    gap: 8px;
    padding: 7px 9px;
    border-radius: 7px;
    cursor: pointer;
  }
  .account-option:hover {
    background: var(--panel-2);
  }
  .account-email {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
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
