<script lang="ts">
  import type { Setup } from '../api';
  import Icon from '../Icon.svelte';
  import { home } from '../text';

  /** `pick` opens what would change for one tool. */
  let { tools, pick }: { tools: Setup['tools']; pick?: (tool: Setup['tools'][number]) => void } = $props();
</script>

{#snippet inside(t: Setup['tools'][number])}
  <Icon name={t.state === 'ready' ? 'check' : 'warn'} tone={t.state === 'ready' ? 'ok' : 'held'} /><span class="m"><b>{t.name}</b><small>{t.state === 'conflict' ? t.why : home(t.file)}</small></span><span class="st {t.state === 'ready' ? 'ok' : 'held'}">{{ ready: 'Connected', change: 'Not connected', conflict: 'Needs you' }[t.state]}</span>
{/snippet}

<div class="card">
  {#each tools as t (t.name)}
    {#if pick && t.state === 'change'}<button class="row" title="Show what changes for {t.name}" onclick={() => pick(t)}>{@render inside(t)}</button>
    {:else}<div class="row">{@render inside(t)}</div>{/if}
  {:else}<p class="empty">No tool on this Mac needs a change.</p>{/each}
</div>
