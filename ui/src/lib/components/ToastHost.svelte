<script lang="ts">
  import { toasts, dismissToast } from "../stores";
  import Icon from "./Icon.svelte";
</script>

<div class="toast-host" aria-live="polite">
  {#each $toasts as toast (toast.id)}
    <div class="toast toast-{toast.kind}" role="status">
      <div>
        <div>{toast.message}</div>
        {#if toast.detail}
          <div class="subtle" style="margin-top:4px">{toast.detail}</div>
        {/if}
      </div>
      <button type="button" aria-label="Закрыть" onclick={() => dismissToast(toast.id)}>
        <Icon name="close" size={14} />
      </button>
    </div>
  {/each}
</div>
