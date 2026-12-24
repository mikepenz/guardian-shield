<script lang="ts">
  // What a person never wants on this Mac, whatever else is allowed.
  import type { Settings } from '../api';
  import Pick from '../Pick.svelte';
  import { act, app, deny } from '../state.svelte';

  let { denied }: { denied: Settings['trusted'] } = $props();
  let open = $state(false), name = $state(''), picked = $state('');
  const kinds = $derived((app.data?.lanes ?? []).map((l) => ({ id: l.id, name: l.name })));
  const kind = $derived(picked || (kinds.find((k) => k.id === 'npm') ?? kinds[0])?.id || '');
  const HINTS: Record<string, string> = { npm: 'left-pad or @scope/*', maven: 'group:name or group:*' };
  let field = $state<HTMLInputElement>();
  $effect(() => { if (open) field?.focus(); });
  async function add() {
    if (name.trim() && (await deny(kind, name.trim()))) { name = ''; open = false; }
  }
  const allow = (t: Settings['trusted'][number]) => act(`${t.pattern} can be used again`, 'rule', { kind: 'deny', ecosystem: t.ecosystem, pattern: t.pattern, on: false });
</script>

<section class="sec">
  <header><h3>Never allow</h3></header>
  <div class="card">
    {#each denied as t (`${t.ecosystem} ${t.pattern}`)}
      <div class="row"><span class="m"><b>{t.pattern}</b><small>{t.name}</small></span><button class="btn sm" onclick={() => allow(t)}>Remove</button></div>
    {/each}
    {#if open}
      <form class="row" onsubmit={(e) => { e.preventDefault(); void add(); }}>
        <Pick label="Kind of package" value={kind} options={kinds} pick={(id) => (picked = id)} />
        <input class="field" aria-label="Package" placeholder={HINTS[kind] ?? 'Name of the package'} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={name} bind:this={field} onkeydown={(e) => e.key === 'Escape' && (open = false)} />
        <button class="btn sm" type="button" onclick={() => (open = false)}>Cancel</button>
        <button class="btn sm primary" disabled={!name.trim()}>Block</button>
      </form>
    {:else}
      <div class="row"><span class="m"><b>{denied.length ? 'Block another package' : 'Block a package'}</b><small>It stays blocked even if you trust its publisher or pause the wait</small></span><button class="btn sm" onclick={() => (open = true)}>Add…</button></div>
    {/if}
  </div>
</section>

<style>
  .field { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--line-2); border-radius: 8px; background: var(--surface); }
</style>
