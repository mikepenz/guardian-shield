<script lang="ts">
  // In place of a list that the search or a filter left empty, so that nobody takes it for a list with nothing in it.
  let { what, clear }: { what: string; clear: () => void } = $props();
</script>

<div class="card"><div class="empty"><p>No {what} match.</p><button class="btn sm" style="margin-top:12px" onclick={clear}>Clear filters</button></div></div>
