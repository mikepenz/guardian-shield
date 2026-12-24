<script lang="ts">
  // Nothing is read until a person asks once. What is found lives only as long as this screen.
  import { tick } from 'svelte';
  import { call, explain, type Secret, type Secrets, type Vault } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Aside from '../lib/secrets/Aside.svelte';
  import Detail from '../lib/secrets/Detail.svelte';
  import FirstLook from '../lib/secrets/FirstLook.svelte';
  import List from '../lib/secrets/List.svelte';
  import { groups, matches, missing, verdict } from '../lib/secrets/list';
  import * as store from '../lib/secrets/store';
  import { app, toast } from '../lib/state.svelte';
  import { split } from '../lib/text';

  let looked = $state(store.looked());
  let data = $state.raw<Secrets | null>(null), gone = $state.raw<Secret[]>([]);
  let error = $state(''), busy = $state(false), search = $state('');
  let vault = $state(store.vault()), hidden = $state.raw(store.hidden());
  let list: ReturnType<typeof List> | undefined = $state();
  let again: HTMLButtonElement | undefined = $state();

  const all = $derived(data?.findings ?? []);
  const open = $derived(all.filter((s) => !hidden.includes(s.finding.id)));
  const goneIds = $derived(new Set(gone.map((s) => s.finding.id)));
  const shown = $derived([
    ...groups(open.filter((s) => matches(s, search))),
    ...(gone.length ? [{ id: 'gone', title: 'Not found at the last look', note: '', of: gone.filter((s) => matches(s, search)) }].filter((g) => g.of.length) : []),
  ]);
  const rows = $derived(shown.flatMap((g) => g.of));
  const current = $derived(rows.find((s) => s.finding.id === app.chosen) ?? rows[0]);
  const sentence = (text: string) => `${text.charAt(0).toUpperCase()}${text.slice(1).replace(/\.$/, '')}.`;
  const head = $derived<[string, string]>(data ? verdict(data, open.length)
    : error ? ['Secrets could not be looked for.', `${sentence(explain(error))} Nothing is known about your files.`]
    : ['Looking for secrets…', 'Reading the files. Nothing is changed and nothing is sent.']);

  async function load(asked = false) {
    // A finding that is being worked on stays chosen, also once it is gone from its file.
    if (current) app.chosen = current.finding.id;
    busy = true;
    try {
      const next = await call<Secrets>('secrets');
      if (data) {
        if (asked) toast(JSON.stringify(next) === JSON.stringify(data) ? 'Looked again. Nothing changed.' : 'Looked again');
        gone = missing(gone, data, next).filter((s) => !hidden.includes(s.finding.id));
      }
      data = next;
      error = '';
    } catch (e) {
      // An old answer must not stay on screen as if it were current.
      data = null;
      gone = [];
      error = String(e);
    }
    busy = false;
  }
  if (store.looked()) void load();

  async function first() {
    store.rememberLooked();
    looked = true;
    void load();
    // The button that was pressed is gone, so the focus goes on to the one in its place.
    await tick();
    again?.focus();
  }
  function choose(v: Vault) { vault = v; store.rememberVault(v); }
  async function mark(ids: string[], chosen: string) {
    hidden = ids;
    store.rememberHidden(ids);
    app.chosen = chosen;
    await tick();
    if (chosen) list?.focus(); else again?.focus();
  }
  function hide(id: string) {
    const at = rows.findIndex((s) => s.finding.id === id), next = rows[at + 1] ?? rows[at - 1];
    if (!next) search = '';
    toast('Hidden. You can undo it further down.');
    void mark([...hidden, id], next?.finding.id ?? '');
  }
  function undo(id: string) { search = ''; void mark(hidden.filter((h) => h !== id), id); }
  async function done(id: string) {
    gone = gone.filter((s) => s.finding.id !== id);
    app.chosen = '';
    await tick();
    if (rows.length) list?.focus(); else again?.focus();
  }
</script>

{#if !looked}
  <FirstLook look={first} />
{:else}
  <div class="head">
    <div class="words" aria-live="polite"><h1>{head[0]}</h1><p class="lead">{head[1]}</p></div>
    <button class="btn sm" bind:this={again} aria-busy={busy} onclick={() => busy || load(true)}>{busy ? 'Looking…' : error ? 'Try again' : 'Look again'}</button>
  </div>
  {#if data}
    {#if open.length + gone.length > 8}
      <div class="bar">
        <label class="search"><Icon name="search" size={15} /><input type="search" placeholder="Find a file or key" aria-label="Find a file or key" bind:value={search} /></label>
        <span class="sp"></span>
        <span class="tag">{split(open.map((s) => s.finding))}</span>
      </div>
    {/if}
    {#if current}
      <div class="split">
        <div><List bind:this={list} groups={shown} current={current.finding.id} gone={goneIds} choose={(id) => (app.chosen = id)} /></div>
        {#key current.finding.id}<div class="detail">
          <Detail secret={current} gone={goneIds.has(current.finding.id)} {vault} pick={choose} hide={() => hide(current.finding.id)} done={() => done(current.finding.id)} />
        </div>{/key}
      </div>
    {:else if search && (open.length || gone.length)}
      <div class="card"><p class="empty">No finding fits.</p></div>
    {/if}
    <Aside hidden={all.filter((s) => hidden.includes(s.finding.id))} unread={data.unread} {undo} />
  {/if}
{/if}

<style>
  .words { flex: 1 1 380px; min-width: 0; }
</style>
