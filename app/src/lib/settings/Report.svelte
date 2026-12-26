<script lang="ts">
  // A text for a bug report. It is shown first, since people post such texts in public.
  import { call } from '../api';
  import Icon from '../Icon.svelte';
  import { unfold } from '../motion';
  import { copy, fail } from '../state.svelte';
  let text = $state(''), busy = $state(false);
  async function make() {
    if (text) return void (text = '');
    busy = true;
    try { text = await call<string>('report'); } catch (e) { fail(e); }
    busy = false;
  }
</script>

<div class="row"><span class="m"><b>Report a problem</b><small>Collects versions, settings and log lines, without names of your projects, packages or servers. Nothing is sent.</small></span>
  <button class="btn sm" aria-expanded={!!text} aria-busy={busy} onclick={make}>{busy ? 'Collecting…' : text ? 'Close' : 'Show report'}</button></div>
{#if text}
  <div class="report" transition:unfold>
    <p>Read it before you post it. You can remove whatever you don’t want to share.</p>
    <textarea aria-label="Report" spellcheck="false" bind:value={text}></textarea>
    <button class="btn sm primary" onclick={() => copy(text, 'Report').catch(fail)}><Icon name="copy" size={14} />Copy report</button>
  </div>
{/if}

<style>
  .report { display: grid; justify-items: start; gap: 10px; padding: 13px 16px 14px; border-top: 1px solid var(--line); background: var(--subtle); }
  :global(html[data-dark]) .report { background: var(--hover); }
  p { color: var(--text-2); font-size: 12.5px; }
  textarea { width: 100%; height: 260px; padding: 10px 12px; border: 1px solid var(--line-2); border-radius: 8px; background: var(--surface); color: var(--text); font: 11.5px/1.5 ui-monospace, monospace; resize: vertical; white-space: pre; overflow: auto; }
</style>
