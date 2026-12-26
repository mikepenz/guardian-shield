<script lang="ts">
  import { tick } from 'svelte';
  import { ask, type Mirror } from '../api';
  import Icon from '../Icon.svelte';
  import { unfold } from '../motion';
  import { app } from '../state.svelte';
  import MirrorForm from './MirrorForm.svelte';
  import { sentence, signIn } from './mirror';

  let mirrors = $state<Mirror[]>([]);
  // An older service knows no mirrors. The section then stays away.
  $effect(() => {
    void app.version;
    void ask<Mirror[]>('mirrors').then((a) => (mirrors = a)).catch(() => {});
  });
  const used = $derived(mirrors.some((m) => m.url || m.error));
  /** Most people have no mirror. For them all registries are one line until they ask. */
  let opened = $state(false);
  let editing = $state('');
  /** What a mirror said when it was saved, by registry. */
  let warnings = $state<Record<string, string>>({});
  async function close(registry: string) {
    if (editing !== registry) return;
    editing = '';
    await tick();
    document.getElementById(`mirror-${registry}`)?.focus();
  }
  function saved(registry: string, warning: string | null) {
    opened = true;
    warnings[registry] = warning ?? '';
    void close(registry);
  }
</script>

{#if mirrors.length}
  <section class="sec">
    <header><h3>Mirrors</h3><span>For every project and container</span></header>
    <div class="card">
      {#if !used}
        <button class="row" aria-expanded={opened} onclick={() => { opened = !opened; editing = ''; }}>
          <span class="m"><b>Packages come from the public registries</b><small>If you or your company run a package server of your own, Guardian Shield can fetch from it instead.</small></span>
          <span class="turn" class:up={opened}><Icon name="down" size={15} tone="dim" /></span>
        </button>
      {/if}
      {#if used || opened}
        <div class="reveal" transition:unfold>
        {#each mirrors as m (m.registry)}
          {@const warning = m.url ? warnings[m.registry] : ''}
          <div class="entry">
            <div class="row">
              <span class="m"><b>{m.name}</b>
                <small class="from">{#if m.url}<span class="url">{m.url}</span><span>{signIn(m)}</span>{:else}Public registry{/if}</small></span>
              <button id="mirror-{m.registry}" class="btn sm" class:ghost={!m.url} aria-expanded={editing === m.registry} aria-label={m.url ? `Change the mirror for ${m.name}` : `Set mirror for ${m.name}`}
                onclick={() => (editing = editing === m.registry ? '' : m.registry)}>{m.url ? 'Change…' : 'Set mirror…'}</button>
            </div>
            {#if (m.error || warning) && editing !== m.registry}
              <div class="callout held" role="alert">
                <Icon name="warn" />
                <span><b>{m.error ? sentence(m.error) : `Saved. ${sentence(warning)}`}</b>
                  {m.error ? 'Open “Change…” to fix it.' : 'Check the address and the sign-in under “Change…”.'} Until this works, downloads from {m.name} fail. They never come from the public registry instead.</span>
              </div>
            {/if}
            {#if editing === m.registry}<MirrorForm mirror={m} saved={(w) => saved(m.registry, w)} cancel={() => close(m.registry)} />{/if}
          </div>
        {/each}
        <p class="note">A mirror stands in for a public registry. Your tools and projects stay as they are, and all checks still apply.</p>
        </div>
      {/if}
    </div>
  </section>
{/if}

<style>
  .entry + .entry { border-top: 1px solid var(--line); }
  /* The sign-in goes to its own line as a whole when the address leaves no room. */
  .row .m small.from { display: flex; flex-wrap: wrap; column-gap: 12px; }
  .url { min-width: 0; overflow-wrap: anywhere; color: var(--text-2); }
  .callout { margin: 0 16px 12px; font-size: 13px; overflow-wrap: anywhere; }
  .callout b { display: block; font-weight: 600; }
  .note { padding: 10px 16px; border-top: 1px solid var(--line); color: var(--text-3); font-size: 12.5px; }
  .turn { display: flex; color: var(--text-3); }
  .turn.up { transform: rotate(180deg); }
</style>
