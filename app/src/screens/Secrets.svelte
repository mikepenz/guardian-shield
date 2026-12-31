<script lang="ts">
  // Nothing is read until a person asks, once for each start of the app. What is found stays until it quits.
  import { tick } from 'svelte';
  import { call, explain, type CommitCheck, type Vault } from '../lib/api';
  import Find from '../lib/Find.svelte';
  import NoMatch from '../lib/NoMatch.svelte';
  import Pick from '../lib/Pick.svelte';
  import Aside from '../lib/secrets/Aside.svelte';
  import Commits from '../lib/secrets/Commits.svelte';
  import Conversations from '../lib/secrets/Conversations.svelte';
  import Detail from '../lib/secrets/Detail.svelte';
  import FirstLook from '../lib/secrets/FirstLook.svelte';
  import List from '../lib/secrets/List.svelte';
  import Reads from '../lib/secrets/Reads.svelte';
  import { groups, matches, verdict } from '../lib/secrets/list';
  import { found, look, lost, session, settle } from '../lib/secrets/session.svelte';
  import * as store from '../lib/secrets/store';
  import Seg from '../lib/Seg.svelte';
  import { app, toast } from '../lib/state.svelte';
  import { choices, clock, level, LEVELS, split, WORD, type Level } from '../lib/text';

  const data = $derived(found()), gone = $derived(lost());
  const error = $derived(session.error), busy = $derived(session.busy);
  let search = $state('');
  let vault = $state(store.vault()), hidden = $state.raw(store.hidden());
  let offer = $state(false);
  // The other parts of this screen. They read none of the files here.
  const part = $derived(app.chosen === 'commits' || app.chosen === 'conversations' || app.chosen === 'reads' ? app.chosen : 'files');
  const commits = $derived(part === 'commits');
  const reads = $derived(part === 'reads');
  if (!store.offered()) call<CommitCheck>('commit_check').then((c) => { offer = !c.on && !c.problem && c.gits.some((g) => g.covered); }).catch(() => {});
  function answer(show: boolean) {
    store.rememberOffer();
    offer = false;
    if (show) app.chosen = 'commits';
  }
  let list: ReturnType<typeof List> | undefined = $state();
  let button: HTMLButtonElement | undefined = $state();

  const all = $derived(data?.findings ?? []);
  const open = $derived(all.filter((s) => !hidden.includes(s.finding.id)));
  const goneIds = $derived(new Set(gone.map((s) => s.finding.id)));
  let kind = $state('all'), severity = $state('all');
  const fitting = (s: (typeof all)[number]) => matches(s, search) && (kind === 'all' || s.finding.title === kind) && (severity === 'all' || level(s.finding) === severity);
  function reset() { search = ''; kind = severity = 'all'; }
  const listed = $derived([...open, ...gone]);
  const kinds = $derived(choices(listed.map((s) => s.finding.title)));
  // The worst first, not by name.
  const severities = $derived(choices(listed.map((s) => level(s.finding)), (id) => WORD[id as Level]).sort((a, b) => LEVELS.indexOf(a.id as Level) - LEVELS.indexOf(b.id as Level)));
  const shown = $derived([
    ...groups(open.filter(fitting)),
    ...(gone.length ? [{ id: 'gone', title: 'Not found at the last look', note: '', of: gone.filter(fitting) }].filter((g) => g.of.length) : []),
  ]);
  const rows = $derived(shown.flatMap((g) => g.of));
  const current = $derived(rows.find((s) => s.finding.id === app.chosen) ?? rows[0]);
  const sentence = (text: string) => `${text.charAt(0).toUpperCase()}${text.slice(1).replace(/\.$/, '')}.`;
  const head = $derived<[string, string]>(data ? verdict(data, open.length)
    : error ? ['Secrets could not be looked for.', `${sentence(explain(error))} Nothing is known about your files.`]
    : ['Looking for secrets…', 'Reading the files. Nothing is changed and nothing is sent.']);

  async function again() {
    // A finding that is being worked on stays chosen, also once it is gone from its file.
    if (current && part === 'files') app.chosen = current.finding.id;
    const changed = await look();
    if (changed !== undefined) toast(changed ? 'Looked again' : 'Looked again. Nothing changed.');
  }

  async function first() {
    void look();
    // The button that was pressed is gone, so the focus goes on to the one in its place.
    await tick();
    button?.focus();
  }
  function choose(v: Vault) { vault = v; store.rememberVault(v); }
  async function mark(ids: string[], chosen: string) {
    hidden = ids;
    store.rememberHidden(ids);
    app.chosen = chosen;
    await tick();
    if (chosen) list?.focus(); else button?.focus();
  }
  function hide(id: string) {
    const at = rows.findIndex((s) => s.finding.id === id), next = rows[at + 1] ?? rows[at - 1];
    if (!next) search = '';
    toast('Hidden. You can undo it further down.');
    void mark([...hidden, id], next?.finding.id ?? '');
  }
  function undo(id: string) { search = ''; void mark(hidden.filter((h) => h !== id), id); }
  async function done(id: string) {
    settle(id);
    app.chosen = '';
    await tick();
    if (rows.length) list?.focus(); else button?.focus();
  }
</script>

<div class="which"><Seg label="What to look at" value={part} options={[['files', 'In files'], ['conversations', 'Conversations'], ['commits', 'Commits'], ['reads', 'Reads']]} pick={(to) => (app.chosen = to === 'files' ? '' : to)} /></div>

{#if offer && part === 'files'}
  <div class="callout">
    <span class="m"><b>Stop secrets before they are committed?</b> Commits that would add a token, a private key or a version that is not pinned are stopped on this Mac.</span>
    <button class="btn sm primary" onclick={() => answer(true)}>Show me</button>
    <button class="btn sm ghost" onclick={() => answer(false)}>No thanks</button>
  </div>
{/if}

{#if reads}
  <Reads />
{:else if commits}
  <Commits />
{:else if part === 'conversations'}
  <Conversations />
{:else if !session.looked}
  <FirstLook look={first} />
{:else}
  <div class="head">
    <div class="words" aria-live="polite"><h1>{head[0]}</h1><p class="lead">{head[1]}</p></div>
    {#if data && !busy}<span class="tag">Looked at {clock(session.at)}</span>{/if}
    <button class="btn sm" bind:this={button} aria-busy={busy} onclick={() => busy || again()}>{busy ? 'Looking…' : error ? 'Try again' : 'Look again'}</button>
  </div>
  {#if data}
    {#if listed.length > 1}
      <div class="bar">
        <Find label="Find a file or key" bind:value={search} />
        <Pick label="Kind" all="All kinds" value={kind} options={kinds} pick={(id) => (kind = id)} />
        <Pick label="Severity" all="Any severity" value={severity} options={severities} pick={(id) => (severity = id)} />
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
    {:else if listed.length}
      <NoMatch what="findings" clear={reset} />
    {/if}
    <Aside hidden={all.filter((s) => hidden.includes(s.finding.id))} unread={data.unread} {undo} />
  {/if}
{/if}

<style>
  .words { flex: 1 1 380px; min-width: 0; }
  .which { margin-bottom: 18px; }
  .callout { flex-wrap: wrap; align-items: center; margin: 0 0 18px; }
  .callout .m { flex: 1 1 260px; }
</style>
