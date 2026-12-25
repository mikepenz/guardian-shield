<script lang="ts">
  import Icon from '../Icon.svelte';
  import { app, go } from '../state.svelte';
  import { repositories } from './known.svelte';

  const all = $derived(repositories.all ?? []);
  $effect(() => { void app.version; void repositories.load(); });
  const count = (...status: string[]) => all.filter((r) => status.includes(r.status)).length;
  const summary = $derived([[count('checked'), 'checked'], [count('open'), 'not checked'], [count('refused'), 'refused'], [count('unsafe'), 'without https']].filter(([n]) => n).map((x) => x.join(' ')).join(', '));
</script>

{#if all.length}
  <section class="sec">
    <header><h3>Repositories</h3><span>Found in your projects and settings</span></header>
    <div class="card"><button class="row" onclick={() => go('repositories')}><span class="m"><b>Other repositories</b><small>{summary}</small></span><Icon name="chev" size={15} tone="dim" /></button></div>
  </section>
{/if}
