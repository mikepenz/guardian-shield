<script lang="ts">
  // The line that opens on "Add…" below a list of rules: which kind of package, its name, and for some rules a version.
  import Pick from '../Pick.svelte';
  import { app } from '../state.svelte';

  /** `add` answers whether the line is done with. */
  let { button, versions = false, add, close }: { button: string; versions?: boolean; add: (ecosystem: string, name: string, version: string) => Promise<boolean> | boolean; close: () => void } = $props();
  let name = $state(''), version = $state(''), picked = $state('');
  const kinds = $derived((app.data?.lanes ?? []).map((l) => ({ id: l.id, name: l.name })));
  const kind = $derived(picked || (kinds.find((k) => k.id === 'npm') ?? kinds[0])?.id || '');
  const HINTS: Record<string, string> = { npm: 'left-pad or @scope/*', maven: 'group:name or group:*' };
  let field = $state<HTMLInputElement>();
  $effect(() => { field?.focus(); });
  const escape = (e: KeyboardEvent) => { if (e.key === 'Escape') close(); };
  async function send() {
    if (name.trim() && (await add(kind, name.trim(), version.trim()))) close();
  }
</script>

<form class="row" onsubmit={(e) => { e.preventDefault(); void send(); }}>
  <Pick label="Kind of package" value={kind} options={kinds} pick={(id) => (picked = id)} />
  <input class="field" aria-label="Package" placeholder={HINTS[kind] ?? 'Name of the package'} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={name} bind:this={field} onkeydown={escape} />
  {#if versions}<input class="field version" aria-label="Version, or empty for every new one" placeholder="Version (optional)" autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={version} onkeydown={escape} />{/if}
  <button class="btn sm" type="button" onclick={close}>Cancel</button>
  <button class="btn sm primary" disabled={!name.trim()}>{button}</button>
</form>

<style>
  .field { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--line-2); border-radius: 8px; background: var(--surface); }
  .version { flex: 0 1 150px; }
</style>
