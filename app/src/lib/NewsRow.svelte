<script lang="ts">
  import type { NewsItem } from './api';
  import Icon from './Icon.svelte';
  import Level from './Level.svelte';
  import { link } from './state.svelte';
  import { KINDS, level } from './text';

  let { n, mine = false }: { n: NewsItem; mine?: boolean } = $props();
  let open = $state(false);
</script>

<button class="row" aria-expanded={open} onclick={() => (open = !open)}>
  <span class="eco">{KINDS[n.kind]}</span>
  <span class="m"><b>{n.subject}</b><small class:path={!open}>{n.title}{mine && n.listed ? ` · ${n.listed} is on your list` : ''}</small></span>
  {#if n.severity !== 'Unknown'}<Level level={level({ ...n, malware: false })} />{/if}
</button>
{#if open}
  <div class="told">
    {#if n.summary}<p>{n.summary}</p>{/if}
    <button class="btn sm" onclick={() => link(n.url)}><Icon name="open" size={13} />Open on {n.source}</button>
  </div>
{/if}

<style>
  .eco { line-height: 1.3; }
  .told { display: flex; flex-direction: column; align-items: flex-start; gap: 10px; padding: 2px 16px 14px 94px; }
  .told p { max-width: 68ch; color: var(--text-2); font-size: 13px; overflow-wrap: anywhere; text-wrap: pretty; }
</style>
