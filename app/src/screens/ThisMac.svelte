<script lang="ts" module>
  /** What the last look found, so that coming back shows it at once while the new look runs. */
  let earlier: import('../lib/api').Finding[] | null = null;
</script>

<script lang="ts">
  import { ask, call, explain, type Finding } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { byArea, verdict, worstFirst } from '../lib/mac/areas';
  import Row from '../lib/mac/Finding.svelte';
  import { go, toast } from '../lib/state.svelte';

  let findings = $state<Finding[] | null>(earlier);
  /** Why the service told nothing. */
  let without = $state('');
  let error = $state(''), busy = $state(false);
  let turn = 0;

  async function load(asked = false) {
    const mine = ++turn;
    busy = true;
    try {
      // How administrator rights are given is known to the service only. The rest works without it.
      let missing = '';
      const rights = ask<Finding[]>('posture').catch((e) => { missing = String(e); return []; });
      const next = [...(await rights), ...(await call<Finding[]>('checks'))];
      if (mine !== turn) return;
      without = missing;
      if (asked) toast(JSON.stringify(next) === JSON.stringify(findings) ? 'Checked again. Nothing changed.' : 'Checked again');
      findings = earlier = next;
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
    { title: 'To change', hint: 'Nothing changes until you apply a fix', of: sorted.filter((f) => f.state === 'bad' || f.state === 'weak') },
    { title: 'Not checked', hint: '', of: sorted.filter((f) => f.state === 'unknown') },
    { title: 'Good', hint: '', of: sorted.filter((f) => f.state === 'good') },
  ]);
  const open = $derived(groups.slice(0, 2).filter((g) => g.of.length));
  const good = $derived(groups[2]);
  const old = $derived(without.includes('unknown variant'));
  const head = $derived<[string, string]>(findings && without && findings.every((f) => f.state === 'good') ? ['Some things could not be checked.', 'What was checked is good. The rest doesn’t count as good.']
    : findings ? verdict(findings)
    : error ? ['This Mac could not be checked.', explain(error)]
    : ['Checking this Mac…', 'Reading a few settings. Nothing is changed.']);
</script>

<svelte:window onfocus={() => load()} />

{#snippet section(g: (typeof groups)[number])}
  <section class="sec">
    <header><h3>{g.title}</h3>{#if g.hint}<span>{g.hint}</span>{/if}</header>
    {#if g.title === 'To change'}
      {#each g.of as f, i (f.id)}<div class="card one-finding"><Row finding={f} first={i === 0} again={load} /></div>{/each}
    {:else}
      {#each byArea(g.of) as a (a.title)}
        <h4 class="about">{a.title}</h4>
        <div class="card list">{#each a.of as f (f.id)}<Row finding={f} again={load} />{/each}</div>
      {/each}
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
  {#if without}<div class="callout held"><Icon name="warn" /><span>Administrator rights were not checked. {old ? 'The background service has to be updated first.' : `${explain(without)}.`}</span></div>
  {:else}<p class="private">Agents can’t see the results about administrator rights.</p>{/if}
{/if}

<style>
  .words { flex: 1 1 380px; min-width: 0; }
  .about { margin: 14px 0 6px; color: var(--text-3); font-size: 12.5px; font-weight: 500; }
  header + .about { margin-top: 0; }
  .one-finding + .one-finding { margin-top: 10px; }
  .list > :global(* + *) { border-top: 1px solid var(--line); }
  .sec > header { flex-wrap: wrap; }
  .private { color: var(--text-3); font-size: 12.5px; }
</style>
