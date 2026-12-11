<script lang="ts">
  let {
    current = 0,
    total = null,
    indeterminate = false
  }: { current?: number; total?: number | null; indeterminate?: boolean } = $props();

  let percent = $derived(total && total > 0 ? Math.min(100, Math.round((current / total) * 100)) : 0);
</script>

<div class="progress" class:indeterminate={indeterminate || !total} title={`${current}${total ? ` / ${total}` : ""}`}>
  <span style:width="{indeterminate || !total ? 40 : percent}%"></span>
</div>
