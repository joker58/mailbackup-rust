<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    open = false,
    title = "",
    wide = false,
    onclose,
    children,
    footer
  }: {
    open?: boolean;
    title?: string;
    wide?: boolean;
    onclose?: () => void;
    children?: Snippet;
    footer?: Snippet;
  } = $props();

  function close() {
    onclose?.();
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (open && event.key === "Escape") close();
  }}
/>

{#if open}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) close();
    }}
  >
    <div
      class="modal"
      class:wide
      role="dialog"
      aria-modal="true"
      aria-label={title}
      tabindex="-1"
    >
      <div class="modal-head">
        <div class="modal-title">{title}</div>
        <button class="btn btn-ghost btn-icon" type="button" aria-label="Закрыть" onclick={close}>
          <Icon name="close" size={16} />
        </button>
      </div>
      <div class="modal-body">
        {@render children?.()}
      </div>
      {#if footer}
        <div class="modal-foot">
          {@render footer()}
        </div>
      {/if}
    </div>
  </div>
{/if}
