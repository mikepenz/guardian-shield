<script lang="ts">
  import type { Setup } from '../api';
  import Icon from '../Icon.svelte';
  import { home } from '../text';

  let { tools }: { tools: Setup['tools'] } = $props();
</script>

<div class="card">
  {#each tools as t (t.name)}
    <div class="row"><Icon name={t.state === 'ready' ? 'check' : 'warn'} tone={t.state === 'ready' ? 'ok' : 'held'} /><span class="m"><b>{t.name}</b><small>{t.state === 'conflict' ? t.why : home(t.file)}</small></span><span class="st {t.state === 'ready' ? 'ok' : 'held'}">{{ ready: 'Connected', change: 'Not connected', conflict: 'Needs you' }[t.state]}</span></div>
  {:else}<p class="empty">No tool on this Mac needs a change.</p>{/each}
</div>
