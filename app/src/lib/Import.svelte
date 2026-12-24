<script lang="ts">
  import { call, on, type Import } from './api';
  import Icon from './Icon.svelte';
  import { fail, refresh, toast } from './state.svelte';
  import { ago, home, plural } from './text';

  let d = $state<Import | null>(null);
  let picked = $state<string[]>([]);
  let progress = $state<{ folders: number; lockfiles: number } | null>(null);
  const all = $derived([...new Set([...(d?.usual ?? []), ...picked, ...(d?.folders ?? [])])]);
  async function load(first = false) {
    try {
      d = await call<Import>('import_state');
      if (first) picked = d.folders.length ? d.folders : d.usual;
    } catch (e) { fail(e); }
  }
  void load(true);
  on('import', (p) => {
    const event = p as { done?: boolean; error?: string; folders: number; lockfiles: number };
    if (!event.done) { progress = event; return; }
    progress = null;
    if (event.error) fail(event.error);
    void load().then(refresh);
  });
  async function start() {
    try { await call('import_run', { folders: $state.snapshot(picked) }); await load(); } catch (e) { fail(e); }
  }
  async function add() {
    try {
      const folder = await call<string>('choose_folder');
      if (folder && !picked.includes(folder)) picked.push(folder);
    } catch (e) { fail(e); }
  }
  const flip = (f: string) => (picked = picked.includes(f) ? picked.filter((p) => p !== f) : [...picked, f]);
  const status = $derived(d?.running
    ? progress ? `${plural(progress.folders, 'folder')} and ${plural(progress.lockfiles, 'lockfile')} so far` : 'Looking…'
    : d?.at ? `Last looked ${ago(d.at, Date.now() / 1000)}: ${plural(d.projects, 'project')}, ${plural(d.packages, 'package version')}` : 'Reads only lockfiles and the caches of your tools. Nothing leaves this Mac.');
</script>

{#if d}
  <div class="card">
    <div class="row"><span class="m"><b>Look for packages you already have</b><small>{status}</small></span>
      {#if d.running}<button class="btn sm" onclick={() => { void call('import_stop'); toast('Stopping'); }}>Stop</button>
      {:else}<button class="btn sm" class:primary={!d.at} disabled={!picked.length} onclick={start}>{d.at ? 'Look again' : 'Start'}</button>{/if}</div>
    <div class="where">
      {#each all as f (f)}<button class="chip" aria-pressed={picked.includes(f)} disabled={d.running} onclick={() => flip(f)}>{#if picked.includes(f)}<Icon name="check" size={13} />{/if}{home(f)}</button>{/each}
      <button class="btn sm ghost" disabled={d.running} onclick={add}>Add a folder…</button>
    </div>
  </div>
{/if}

<style>
  .where { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 12px 16px; border-top: 1px solid var(--line); }
  .chip { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 11px; border: 1px solid var(--line-2); border-radius: 999px; color: var(--text-3); font-size: 13px; }
  .chip[aria-pressed='true'] { color: var(--text); background: var(--press); }
</style>
