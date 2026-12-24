<script lang="ts">
  let { title, text, on, busy = false, why = '', flip }: { title: string; text: string; on: boolean; busy?: boolean; why?: string; flip: () => unknown } = $props();
</script>

<div class="row">
  <span class="m"><b>{title}</b><small>{text}</small><small class="why" role="status">{why}</small></span>
  <button class="toggle" role="switch" aria-checked={on} aria-label={title} aria-disabled={busy} onclick={() => busy || flip()}></button>
</div>

<style>
  .why { color: var(--warn) !important; } .why:empty { display: none; }
  .toggle[aria-disabled='true'] { opacity: .5; cursor: default; }
  :global(.row + .row) { border-top: 1px solid var(--line); }
</style>
