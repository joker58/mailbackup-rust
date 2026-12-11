<script lang="ts">
  import type { KindState } from "../types";

  let { state, size = 9 }: { state: KindState; size?: number } = $props();

  const label: Record<KindState, string> = {
    ok: "ОК",
    error: "Ошибка",
    running: "Выполняется",
    cancelled: "Остановлено",
    never: "Ещё не копировался",
    notconfigured: "Не настроено"
  };
</script>

{#if state === "notconfigured"}
  <span class="dash" title={label[state]} aria-label={label[state]}>–</span>
{:else}
  <span
    class="dot dot-{state}"
    style:width="{size}px"
    style:height="{size}px"
    title={label[state]}
    aria-label={label[state]}
  ></span>
{/if}
