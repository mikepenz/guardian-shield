<script lang="ts">
  // What is left out of the list, closed until asked for: what a person hid, and files that could not be read.
  import type { Secret, Secrets } from '../api';
  import { home, plural } from '../text';
  import { row } from './list';

  let { hidden, unread, undo }: { hidden: Secret[]; unread: Secrets['unread']; undo: (id: string) => void } = $props();
</script>

{#if hidden.length}
  <details class="card">
    <summary>{plural(hidden.length, 'finding')} marked as not a secret</summary>
    {#each hidden as { finding: f } (f.id)}
      <div class="row"><span class="m"><b>{row(f).name}</b><small>{home(f.file)}, line {f.line}</small></span><button class="btn sm" aria-label="Undo for {row(f).name} in {home(f.file)}" onclick={() => undo(f.id)}>Undo</button></div>
    {/each}
  </details>
{/if}
{#if unread.length}
  <details class="card">
    <summary>{plural(unread.length, 'file')} could not be read</summary>
    {#each unread as u (u.file)}
      <div class="row"><span class="m"><b>{home(u.file)}</b><small>{u.why}</small></span></div>
    {/each}
  </details>
{/if}

<style>
  details { margin-top: 14px; }
  summary { padding: 11px 16px; color: var(--text-2); font-size: 13px; cursor: pointer; }
  summary:hover { background: var(--hover); }
  summary:focus-visible { outline-offset: -2px; }
  .row { border-top: 1px solid var(--line); }
  .row b, .row small { overflow-wrap: anywhere; }
</style>
