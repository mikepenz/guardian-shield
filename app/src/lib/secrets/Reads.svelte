<script lang="ts">
  // Which programs open files with secrets. It only watches: nothing is refused.
  import { ask, call, explain, type Read, type Watched } from '../api';
  import Find from '../Find.svelte';
  import Icon from '../Icon.svelte';
  import NoMatch from '../NoMatch.svelte';
  import Pick from '../Pick.svelte';
  import Seg from '../Seg.svelte';
  import { act, app, fail, inspect, update } from '../state.svelte';
  import { ago, choices, fits, home, plural } from '../text';

  let data = $state.raw<Watched | null>(null);
  let error = $state(''), key = $state('');

  async function load() {
    try { data = await ask<Watched>('watch-list'); error = ''; }
    catch (e) {
      data = null; error = explain(e);
      // An older service refuses what it does not know, with words that say nothing here.
      if (!app.setup) await inspect();
    }
  }
  const old = $derived(!data && !!app.setup?.installed && !app.setup.service);
  $effect(() => { void app.version; void load(); });
  // The watcher starting, or failing, changes nothing in the database, so this asks again while it is looked at.
  $effect(() => { const again = setInterval(() => { if (!document.hidden) void load(); }, 3000); return () => clearInterval(again); });

  async function set(said: string, name: 'watch' | 'watch_model', on: boolean) {
    await act(said, 'set', { key: name, value: on ? 1 : 0 });
    await load();
  }
  async function saveKey(value: string | null) {
    if (await act(value ? 'Key saved' : 'Key removed', 'watch-key', { key: value })) key = '';
    await load();
  }
  const openAccess = () => call('open_full_disk_access').catch((e) => fail(e));

  let search = $state(''), program = $state('all'), secret = $state('all'), level = $state('all');
  const name = (path: string) => path.slice(path.lastIndexOf('/') + 1);
  const narrowed = $derived(!!search || program !== 'all' || secret !== 'all' || level !== 'all');
  function reset() { search = ''; program = secret = level = 'all'; }
  const everything = $derived([...(data?.accesses ?? []), ...(data?.accepted ?? [])]);
  const programs = $derived(choices(everything.map((a) => name(a.program))));
  const secrets = $derived(choices((data?.accesses ?? []).map((a) => a.kind)));
  const found = $derived((data?.accesses ?? []).filter((a) => (program === 'all' || name(a.program) === program) && (secret === 'all' || a.kind === secret)
    && fits(search, home(a.program), home(a.file), a.kind, a.why, a.parents)));
  // An accepted one has no kind of secret and no level, so a filter by those leaves it out.
  const accepted = $derived(secret !== 'all' || level !== 'all' ? [] : (data?.accepted ?? []).filter((y) => (program === 'all' || name(y.program) === program) && fits(search, home(y.program), y.file)));
  // Alerts first, on their own. The rest is there to be looked at, not to worry about.
  const groups = $derived([
    { title: 'Look at these', note: 'You were notified', of: level === '1' ? [] : found.filter((a) => a.level === 2) },
    { title: 'Also seen', note: 'Not usual, but nothing points to an attack', of: level === '2' ? [] : found.filter((a) => a.level === 1) },
  ].filter((g) => g.of.length));
  const alerts = $derived(data?.accesses.filter((a) => a.level === 2).length ?? 0);
  const head = $derived<[string, string]>(
    old ? ['The background service needs an update.', 'It is from another version than this app, so it can’t watch reads yet.']
    : !data ? ['Reads of secret files', '']
    : !data.on ? ['Nobody watches who reads your secrets.', 'A malicious package or an agent can read your keys and tokens without a trace.']
    : data.state !== 'running' ? ['Watching is not running yet.', 'It is turned on, but nothing is seen at the moment.']
    : [alerts ? `${plural(alerts, 'read')} to look at.` : 'Reads of secret files are watched.', 'Nothing is refused. Tools that are known to use a file are not listed.']);
  const status = $derived(
    !data?.on ? ''
    : data.state === 'no-access' ? 'macOS needs your permission: turn on Full Disk Access for Guardian Shield’s watcher in System Settings. It starts by itself a moment later.'
    : data.state === 'missing' ? 'This version has no watcher. It needs a permission of Apple that releases don’t have yet.'
    : data.state === 'failed' ? `The watcher stopped: ${data.detail || 'no reason given'}`
    : data.state === 'off' ? 'Starting…' : '');
  // From the first program down to the one that started it.
  const chain = (a: Read) => a.parents.split(' < ').filter(Boolean).reverse();
  // What a program says about its developer counts for nothing until it is checked.
  const signer = (a: Read) => {
    if (a.signer === 'Apple') return 'Apple, as part of macOS';
    if (!a.signer) return 'No developer';
    return [`Says it is from team ${a.signer}, which could not be checked`, `Team ${a.signer}, checked, but code can be put into it`, `Team ${a.signer}, checked with Apple’s certificate`][a.proof];
  };
  // How long a yes would hold, said before it is given.
  const holds = (who: string) => (who.startsWith('team:')
    ? 'Either holds for this program of this developer, also after updates.'
    : 'Either holds for exactly this build. After a change you are told. Code can still be slipped into it as it starts.');
  async function accept(a: Read) {
    await act('Accepted', 'watch-accept', { id: a.id, program: a.program, file: a.file });
    await load();
  }
  async function approve(a: Read) {
    await act(`${name(a.program)} is approved`, 'watch-approve', { id: a.id, program: a.program });
    await load();
  }
  const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
</script>

<div class="head"><div aria-live="polite"><h1>{head[0]}</h1><p class="lead">{head[1]}</p></div></div>

{#if old}
  <div class="fix">
    <button class="btn primary" disabled={app.updating} onclick={update}>{app.updating ? 'Updating…' : 'Update now'}</button>
    <span>macOS asks for your password. Downloads fail for a few seconds.</span>
  </div>
{:else if error}<div class="callout held">{error}</div>{/if}

{#if data}
  <section class="sec">
    <div class="card">
      <div class="row">
        <span class="m"><b>Watch reads of secret files</b><small>SSH keys, cloud and registry logins, agent settings, shell profiles and histories. Only paths and program names are kept, on this Mac, for 30 days.</small></span>
        <button class="toggle" role="switch" aria-checked={data.on} aria-label="Watch reads of secret files" disabled={!data.on && !data.available} onclick={() => set(data!.on ? 'No longer watching' : 'Watching', 'watch', !data!.on)}></button>
      </div>
    </div>
    {#if status}<div class="callout held"><span class="m">{status}</span>{#if data.state === 'no-access'}<button class="btn sm" onclick={openAccess}>Open System Settings</button>{/if}</div>
    {:else if !data.available}<div class="callout">This version has no watcher. It needs a permission of Apple that releases don’t have yet.</div>{/if}
  </section>

  <section class="sec">
    <header><h3>Second opinion</h3><span>{data.model.name}, through OpenRouter</span></header>
    <div class="card">
      <div class="row">
        <span class="m"><b>Ask a model about what is not usual</b><small>Sends the program’s name, the kind of folder it is in, who signed it, the names of the programs that started it and the kind of secret. Never file contents or paths, though the name of a program of your own can say what you work on. It can raise an alarm, never silence one.</small></span>
        <button class="toggle" role="switch" aria-checked={data.model.on} aria-label="Ask a model about what is not usual" disabled={!data.model.on && !data.model.has_key} onclick={() => set(data!.model.on ? 'No longer asking a model' : 'A model is asked', 'watch_model', !data!.model.on)}></button>
      </div>
      <div class="row">
        <span class="m"><b>Your OpenRouter key</b><small>{data.model.has_key ? 'Saved in the keychain of this Mac. It is not shown again.' : 'Kept in the keychain of this Mac. Requests are billed to you.'}</small></span>
        {#if data.model.has_key}<button class="btn sm" onclick={() => saveKey(null)}>Remove</button>
        {:else}
          <form class="key" onsubmit={(e) => { e.preventDefault(); if (key.trim()) void saveKey(key.trim()); }}>
            <input type="password" bind:value={key} placeholder="sk-or-…" aria-label="OpenRouter key" autocomplete="off" spellcheck="false" />
            <button class="btn sm primary" disabled={!key.trim()}>Save</button>
          </form>
        {/if}
      </div>
    </div>
    {#if data.model.problem}<div class="callout held">{data.model.problem}</div>{/if}
  </section>

  {#if everything.length > 1}
    <div class="bar">
      <Find label="Find a read" bind:value={search} />
      <Pick label="Program" all="All programs" value={program} options={programs} pick={(id) => (program = id)} />
      <Pick label="Secret" all="All secrets" value={secret} options={secrets} pick={(id) => (secret = id)} />
      <span class="sp"></span>
      <Seg label="Which reads" value={level} options={[['all', 'All'], ['2', 'To look at'], ['1', 'Not usual']]} pick={(id) => (level = id)} />
    </div>
  {/if}
  {#each groups as g, i (g.title)}
    <section class="sec">
      <header><h3>{g.title}</h3><span>{g.note}</span></header>
      <div class="card">
        {#each g.of as a (a.id)}
          <details>
            <summary class="row">
              <Icon name={a.level === 2 ? 'warn' : 'unknown'} tone={a.level === 2 ? 'bad' : 'dim'} />
              <span class="m">
                <b>{name(a.program)} <span>{a.wrote ? 'changed' : 'read'}</span> {a.file}</b>
                <small>{capital(a.why)}</small>
              </span>
              <span class="when">{ago(a.last, data.now)}{#if a.count > 1}<small>{a.count} times</small>{/if}</span>
              <span class="turn"><Icon name="chev" size={14} /></span>
            </summary>
            <dl class="facts">
              <dt>Secret</dt><dd>{a.kind}</dd>
              <dt>Program</dt><dd>{home(a.program)}</dd>
              <dt>Signed by</dt><dd>{signer(a)}</dd>
              {#if a.parents}<dt>Started by</dt><dd><span class="chain">{#each chain(a) as c, i}{#if i}<Icon name="chev" size={12} />{/if}<span title={home(c)}>{name(c)}</span>{/each}</span></dd>{/if}
              {#if a.score !== null}<dt>Model</dt><dd>{Math.round(a.score * 100)}% likely to be theft</dd>{/if}
              {#if a.count > 1}<dt>First seen</dt><dd>{ago(a.first, data.now)}</dd>{/if}
            </dl>
            <div class="yes">
              {#if a.who}
                <button class="btn sm" title="Only for {a.file}" onclick={() => accept(a)}>This is fine</button>
                <button class="btn sm" title="For every file with secrets, also to change it" onclick={() => approve(a)}>Approve program…</button>
                <span>“This is fine” covers this file, “Approve program” every file with secrets. {holds(a.who)}</span>
              {:else if a.refused}<span>This can’t be approved, because {a.refused}.</span>
              {:else}<span>An earlier version saw this and did not note which program it was. You can approve it once it opens the file again.</span>{/if}
            </div>
          </details>
        {/each}
      </div>
      {#if i === groups.length - 1 && !narrowed}<p class="empties"><button class="btn sm ghost" onclick={() => act('Cleared', 'watch-clear').then(load)}>Clear list</button></p>{/if}
    </section>
  {:else}
    {#if narrowed && data.accesses.length}{#if !accepted.length}<NoMatch what="reads" clear={reset} />{/if}
    {:else if data.on && data.state === 'running'}<div class="card"><p class="empty">Nothing unusual was seen.</p></div>{/if}
  {/each}

  {#if accepted.length}
    <section class="sec">
      <header><h3>Accepted</h3><span>Not listed or notified</span></header>
      <div class="card">
        {#each accepted as y (`${y.who} ${y.file} ${y.wrote}`)}
          <div class="row">
            <span class="m"><b>{name(y.program)} {y.file ? `may ${y.wrote ? 'change' : 'read'} ${y.file}` : 'is approved for every file with secrets'}</b><small>{home(y.program)} · {y.who.startsWith('team:') ? 'also after updates' : 'this exact build'}</small></span>
            <button class="btn sm" aria-label="Stop accepting {name(y.program)} for {y.file || 'every file'}" onclick={() => act('Removed', 'watch-forget', { who: y.who, file: y.file, wrote: y.wrote }).then(load)}>Remove</button>
          </div>
        {/each}
      </div>
    </section>
  {/if}
{/if}

<style>
  details + details { border-top: 1px solid var(--line); }
  summary { list-style: none; cursor: pointer; text-align: left; }
  summary::-webkit-details-marker { display: none; }
  summary:hover { background: var(--hover); }
  summary .m b, summary .m small { overflow-wrap: anywhere; }
  /* The program is what one looks for, so the verb steps back. */
  summary b span { color: var(--text-2); font-weight: 400; }
  .when { flex: none; text-align: right; color: var(--text-3); font-size: 12.5px; }
  .when small { display: block; }
  .turn { display: flex; flex: none; color: var(--text-3); transition: transform var(--d-s) var(--out); }
  details[open] .turn { transform: rotate(90deg); }
  /* In line with the title, past the icon. */
  .facts { margin: 0; padding: 4px 16px 16px 46px; font-size: 13px; }
  .facts dd { min-width: 0; overflow-wrap: anywhere; }
  .yes { display: flex; align-items: center; gap: 12px; padding: 0 16px 16px 46px; }
  .yes span { color: var(--text-3); font-size: 12.5px; }
  .yes .btn { flex: none; }
  .row .m b, .row .m small { overflow-wrap: anywhere; }
  .empties { display: flex; justify-content: flex-end; margin-top: 8px; }
  .callout .m { flex: 1; }
  .fix { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; }
  .fix span { color: var(--text-3); font-size: 12.5px; }
  .key { display: flex; gap: 6px; }
  .key input { width: 200px; height: 28px; padding: 0 9px; border: 1px solid var(--line-2); border-radius: 7px; background: var(--surface); color: inherit; font: inherit; font-size: 13px; }
  .toggle:disabled { opacity: .5; cursor: default; }
</style>
