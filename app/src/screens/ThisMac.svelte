<script lang="ts">
  import { ask, explain, type Finding } from '../lib/api';
  import { verdict, worstFirst } from '../lib/mac/areas';
  import Row from '../lib/mac/Finding.svelte';
  import { go, toast } from '../lib/state.svelte';

  let findings = $state<Finding[] | null>(null);
  let error = $state(''), busy = $state(false);
  let turn = 0;

  async function load(asked = false) {
    const mine = ++turn;
    busy = true;
    try {
      const next = await ask<Finding[]>('posture');
      if (mine !== turn) return;
      if (asked) toast(JSON.stringify(next) === JSON.stringify(findings) ? 'Checked again. Nothing changed.' : 'Checked again');
      findings = next;
      error = '';
    } catch (e) {
      if (mine !== turn) return;
      // An old answer must not stay on screen as if it were current.
      findings = null;
      error = String(e);
    }
    busy = false;
  }
  void load();

  const sorted = $derived(worstFirst(findings ?? []));
  const groups = $derived([
    { title: 'To change', hint: 'You make these changes. The app changes nothing yet.', of: sorted.filter((f) => f.state === 'bad' || f.state === 'weak') },
    { title: 'Not checked', hint: '', of: sorted.filter((f) => f.state === 'unknown') },
    { title: 'Good', hint: '', of: sorted.filter((f) => f.state === 'good') },
  ]);
  const open = $derived(groups.slice(0, 2).filter((g) => g.of.length));
  const good = $derived(groups[2]);
  const old = $derived(error.includes('unknown variant'));
  const head = $derived<[string, string]>(findings ? verdict(findings)
    : error ? ['This Mac could not be checked.', explain(error)]
    : ['Checking this Mac…', 'Reading a few settings. Nothing is changed.']);
</script>

<svelte:window onfocus={() => load()} />

{#snippet section(g: (typeof groups)[number])}
  <section class="sec">
    <header><h3>{g.title}</h3>{#if g.hint}<span>{g.hint}</span>{/if}</header>
    {#if g.title === 'To change'}
      {#each g.of as f (f.id)}<div class="card one-finding"><Row finding={f} /></div>{/each}
    {:else}
      <div class="card list">{#each g.of as f (f.id)}<Row finding={f} />{/each}</div>
    {/if}
  </section>
{/snippet}

<div class="head">
  <div class="words" aria-live="polite"><h1>{head[0]}</h1><p class="lead">{head[1]}</p></div>
  <div class="acts">
    {#if old}<button class="btn sm primary" onclick={() => go('setup')}>Update the service…</button>{/if}
    <button class="btn sm" aria-busy={busy} onclick={() => load(true)}>{busy ? 'Checking…' : 'Check again'}</button>
  </div>
</div>
{#if findings}
  <div class:cols={open.length && good.of.length}>
    {#if open.length}<div>{#each open as g (g.title)}{@render section(g)}{/each}</div>{/if}
    {#if good.of.length}<div>{@render section(good)}</div>{/if}
  </div>
  <p class="private">Agents can’t see this screen’s results.</p>
{/if}

<style>
  .words { flex: 1 1 380px; min-width: 0; }
  .one-finding + .one-finding { margin-top: 10px; }
  .list > :global(* + *) { border-top: 1px solid var(--line); }
  .sec > header { flex-wrap: wrap; }
  .private { color: var(--text-3); font-size: 12.5px; }
</style>
