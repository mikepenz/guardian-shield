<script lang="ts">
  import { ask, explain, type Alerts } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import NewsRow from '../lib/NewsRow.svelte';
  import NotificationReminder from '../lib/NotificationReminder.svelte';
  import Seg from '../lib/Seg.svelte';
  import { act, app, go, link } from '../lib/state.svelte';
  import { ago, plural } from '../lib/text';

  let data = $state<Alerts | null>(null);
  let problem = $state('');
  let word = $state('');
  $effect(() => {
    void app.version;
    let current = true;
    void ask<Alerts>('alerts')
      .then((a) => { if (current) { data = a; problem = ''; } })
      .catch((e) => { if (current) problem = explain(e); });
    return () => { current = false; };
  });

  const on = $derived(!!data?.feeds.some((f) => f.on));
  const wanted = $derived(!!data && (data.words.length > 0 || data.rest_min > 0));
  const save = (words: string[]) => act('Saved', 'alert-words', { words });
  async function add(e: Event) {
    e.preventDefault();
    if (word.trim() && (await save([...data!.words, word]))) word = '';
  }
  const flip = (f: Alerts['feeds'][number]) => act(f.on ? `${f.name} is off, and what it brought is removed` : `${f.name} is on`, 'set', { key: `feed:${f.id}`, value: f.on ? 0 : 1 });
  const HOMES: Record<string, string> = { pwnwatch: 'https://pwn.watch', hibp: 'https://haveibeenpwned.com' };
</script>

<button class="btn sm ghost back" onclick={() => go(app.chosen === 'news' ? 'news' : 'settings')}><Icon name="back" size={14} />{app.chosen === 'news' ? 'News' : 'Settings'}</button>
<div class="head"><div><h1>Alerts and feeds</h1><p class="lead">What to be told about new attacks. Problems in your own packages and malware are told as before.</p></div></div>

{#if data}
  {#if wanted && on}<NotificationReminder />{/if}
  <section class="sec">
    <header><h3>Feeds</h3><span>Off until you turn them on</span></header>
    <div class="card">
      {#each data.feeds as f (f.id)}
        <div class="row">
          <span class="m"><b>{f.name}</b><small>{f.what}{f.on ? (f.checked ? ` Updated ${ago(f.checked, app.data?.now ?? f.checked)}.` : ' Loading…') : ''}</small></span>
          {#if HOMES[f.id]}<button class="btn sm ghost" onclick={() => link(HOMES[f.id]!)}><Icon name="open" size={13} />Site</button>{/if}
          <button class="toggle" role="switch" aria-checked={f.on} aria-label={f.name} onclick={() => flip(f)}></button>
        </div>
      {/each}
    </div>
    <p class="key">A feed sees your IP address and that you ask for its public list. Your list and your packages stay on this Mac.</p>
  </section>

  <section class="sec">
    <header><h3>Your list</h3><span>Services, products or any word</span></header>
    <form class="words" onsubmit={add}>
      {#each data.words as w (w)}<button type="button" class="btn sm" aria-label="Remove {w}" onclick={() => save(data!.words.filter((x) => x !== w))}>{w}<Icon name="close" size={12} /></button>{/each}
      <label class="search"><input type="text" placeholder="Apache, GitHub, npm…" aria-label="A word for your list" maxlength="40" bind:value={word} /></label>
      <button class="btn sm" disabled={!word.trim()}>Add</button>
    </form>
  </section>

  <section class="sec">
    <header><h3>When to notify</h3></header>
    <div class="card">
      <div class="row">
        <span class="m"><b>About things on your list</b><small>{data.words.length ? data.words.join(', ') : 'Your list is empty, so only the rating below counts'}</small></span>
        <Seg label="Rating for your list" value={data.list_min} options={[[0, 'Any rating'], [3, 'High and up'], [4, 'Critical']]} pick={(v) => act('Saved', 'set', { key: 'alert_list', value: v })} />
      </div>
      <div class="row">
        <span class="m"><b>About everything else</b><small>Whether or not it is on your list</small></span>
        <Seg label="Rating for everything else" value={data.rest_min} options={[[0, 'Never'], [4, 'Critical'], [3, 'High and up']]} pick={(v) => act('Saved', 'set', { key: 'alert_rest', value: v })} />
      </div>
    </div>
    <p class="key">Leaked accounts have no rating, so they are told only when your list names the service.</p>
  </section>

  <section class="sec">
    <header><h3>In the last 7 days</h3><span>{on ? `You would have got ${plural(data.total, 'notification')}` : 'Turn a feed on to see'}</span></header>
    {#if on}
      <div class="card">
        {#each data.examples as n (`${n.feed} ${n.key}`)}<NewsRow {n} mine />{:else}<p class="empty">{wanted ? 'Nothing matched.' : 'Nothing is told yet. Add to your list, or choose a rating for everything else.'}</p>{/each}
      </div>
      {#if data.total > 70}<p class="key">That is more than ten a day. A shorter list or a higher rating keeps them worth reading.</p>{/if}
    {/if}
  </section>
{:else if problem}<div class="card"><p class="empty">{problem}</p></div>
{:else}<div class="card"><p class="empty">Looking…</p></div>{/if}

<style>
  .words { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .words .search input { width: 180px; }
  .card :global(.row ~ .row), .card :global(.told + .row) { border-top: 1px solid var(--line); }
</style>
