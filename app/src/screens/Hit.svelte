<script lang="ts">
  import Code from '../lib/Code.svelte';
  import { call, explain } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { causes, LEVELS } from '../lib/hit/hit';
  import { check, keep, list, session, ticked, type List } from '../lib/hit/session.svelte';
  import { act, app, copy, fail, link } from '../lib/state.svelte';
  import { home, moment, plural } from '../lib/text';

  const answer = $derived(session.answer), report = $derived(answer?.report);
  const incident = $derived(app.data?.incident);
  const now = $derived(app.data?.now ?? Date.now() / 1000);
  const warning = $derived(answer?.warning ?? app.data?.revoke_warning);
  const sure = $derived(!!report?.traces.some((t) => t.sure));
  const copies = $derived(!!report?.hits.some((h) => h.copies.length));
  const found = $derived(!!report && (report.hits.length > 0 || report.traces.length > 0));
  const head = $derived<[string, string]>(
    session.busy ? ['Looking…', 'Reading your projects, caches and startup items. Nothing is changed.']
    : !report ? incident ? ['Malware may be on this Mac.', 'Check what is here, then take the steps in order.']
      : ['Am I hit?', 'Looks whether known malware is on this Mac, and what it may have left behind.']
    : copies || sure ? ['Known malware was found.', 'Nothing was changed. Take the steps below in order.']
    : report.hits.length ? ['Malware was used here. No copy was found.', 'It may have run when it was installed.']
    : report.traces.length ? ['Something has a name that malware uses.', 'A legitimate file or program can have that name too. Look at it before you act.']
    : report.matched ? ['No known traces found.', 'This does not show that your Mac is clean.']
    : ['The check is not complete.', `The copies on this Mac could not be compared with the advisories: ${explain(answer?.problem)} This says nothing about whether you were hit.`]);

  let done = $state<string[]>([]), replaced = $state<string[]>([]);
  $effect.pre(() => { done = ticked('hit-done', incident?.id ?? 0); replaced = ticked('hit-replaced', incident?.id ?? 0); });
  function tick(which: List, id: string) {
    const all = which === 'hit-done' ? done : replaced;
    const next = all.includes(id) ? all.filter((d) => d !== id) : [...all, id];
    if (which === 'hit-done') done = next; else replaced = next;
    keep(which, incident?.id ?? 0, next);
  }
  function ran() { void check(true); void list(); }
  /** A file is shown in its folder. */
  const show = (path: string, folder: boolean) => call('show_folder', { path: folder ? path : path.slice(0, path.lastIndexOf('/')) }).catch((e) => fail(e));
  const close = () => incident && act('Closed', 'close-incident', { id: incident.id });
</script>

<div class="head">
  <div class="words" aria-live="polite"><h1>{head[0]}</h1><p class="lead">{head[1]}</p></div>
  {#if report && !session.busy}<span class="tag">Looked at {moment(report.at, now)}</span>{/if}
  <button class="btn sm primary" aria-busy={session.busy} onclick={() => check()}>{session.busy ? 'Looking…' : report ? 'Check again' : 'Check now'}</button>
</div>

{#if session.error}<div class="callout bad"><Icon name="stop" /><span class="m">{explain(session.error)}</span></div>{/if}
<!-- The first step says it too. -->
{#if warning && !answer?.steps.length}<div class="callout bad"><Icon name="stop" /><span class="m">{warning}</span></div>{/if}
{#if incident}
  <div class="callout held">
    <Icon name="warn" />
    <span class="m"><b>Open since {moment(incident.opened, now)}.</b> {causes(incident.causes)}. Close it once you are done. Closing only ends the warnings. It changes nothing on this Mac.</span>
    <button class="btn sm" onclick={close}>Close…</button>
  </div>
{/if}

{#if !session.said}
  <div class="callout">
    <span class="m"><b>Did you run something you should not have?</b> A command from a website or a message, an installer, an extension. A check finds only what is known, so the steps are shown either way.</span>
    <button class="btn sm" onclick={ran}>I ran something</button>
  </div>
{/if}

{#if report}
  {#if report.hits.length}
    <section class="sec">
      <header><h3>Packages</h3><span>{plural(report.hits.length, 'version')}</span></header>
      {#each report.hits as h (`${h.ecosystem} ${h.package} ${h.version}`)}
        <div class="card hit">
          <div class="row"><span class="m"><b>{h.package} {h.version}</b><small>{LEVELS[h.level][1]} {h.advisory}</small></span><span class="tag nowrap">{LEVELS[h.level][0]}</span></div>
          {#each h.copies as c (c.path)}
            <div class="row inner"><span class="m"><small class="path">{home(c.path)}</small>{#each c.also as a (a)}<small class="path">{home(a)} stays when the package is removed</small>{/each}</span><button class="btn sm ghost" onclick={() => show(c.path, false)}>Show</button></div>
          {/each}
          {#each h.listed_in as p (p)}<div class="row inner"><span class="m"><small class="path">Named by {home(p)}</small></span></div>{/each}
        </div>
      {/each}
      <p class="key">A match is by name and version. A private package of yours can share both.</p>
    </section>
  {/if}

  {#if report.traces.length}
    <section class="sec">
      <header><h3>Traces</h3><span>What known malware leaves behind</span></header>
      <div class="card">
        {#each report.traces as t (`${t.id} ${t.what} ${t.place}`)}
          <div class="row">
            <span class="m"><b>{t.name}</b>
              <small class="path">{t.what === 'running process' ? `Running process ${t.place}` : home(t.place)}</small>
              <small>{t.sure ? t.in_project ? 'In a project: it can have come with the repository without running here.' : 'Its label, checksum or content fits.' : 'Only the name fits, which can be a legitimate one.'} It takes: {t.steals}.</small></span>
            <button class="btn sm ghost" onclick={() => link(t.sources[0])}>Report</button>
            {#if t.what !== 'running process'}<button class="btn sm ghost" onclick={() => show(t.place, t.what === 'folder')}>Show</button>{/if}
          </div>
        {/each}
      </div>
    </section>
  {/if}
{/if}

{#if answer?.steps.length}
  <section class="sec">
    <header><h3>What to do</h3><span>In this order</span></header>
    <ol class="steps">
      {#each answer.steps as s (s.id)}
        <li class:done={done.includes(s.id)}>
          <label><input type="checkbox" checked={done.includes(s.id)} onchange={() => tick('hit-done', s.id)} /><b>{s.title}</b></label>
          <p>{s.text}</p>
          {#if s.commands.length}
            <Code text={s.commands.join('\n')} />
            <button class="btn sm" onclick={() => copy(s.commands.join('\n'), 'Commands')}><Icon name="copy" size={14} />Copy</button>
          {/if}
        </li>
      {/each}
    </ol>
    <p class="key">Guardian Shield runs none of these. Read a command before you run it.</p>
  </section>

  <section class="sec">
    <header><h3>Secrets within reach</h3>{#if session.reach}<span>{replaced.filter((id) => session.reach?.items.some((i) => i.id === id)).length} of {session.reach.items.length} replaced</span>{/if}</header>
    {#if session.unlisted}<div class="callout bad"><Icon name="stop" /><span class="m">{explain(session.unlisted)}</span></div>{/if}
    {#if !session.reach}
      <div class="card"><div class="row"><span class="m"><b>What could have been read</b><small>Reads the files that the Secrets screen reads, and looks whether other sign-ins are there without opening them. Nothing is sent, and no value is shown.</small></span>
        <button class="btn sm" aria-busy={session.listing} onclick={() => list()}>{session.listing ? 'Looking…' : 'List them'}</button></div></div>
    {:else}
      {#if warning}<div class="callout bad"><Icon name="stop" /><span class="m">{warning}</span></div>{/if}
      {#each session.reach.groups as g, n (g.rank)}
        <p class="rankname">{n + 1}. {g.title}</p>
        <div class="card">
          {#each session.reach.items.filter((i) => i.rank === g.rank) as i (i.id)}
            <label class="row" class:done={replaced.includes(i.id)}>
              <input type="checkbox" checked={replaced.includes(i.id)} onchange={() => tick('hit-replaced', i.id)} />
              <span class="m"><b>{i.title}</b>
                {#if i.place}<small class="path">{home(i.place)}{i.line ? `, line ${i.line}` : ''}</small>{/if}
                <small>{i.replace}</small><small>Look for: {i.misuse}</small></span>
            </label>
          {/each}
        </div>
      {/each}
      {#if session.reach.unread.length}<p class="key">{plural(session.reach.unread.length, 'file')} could not be read: {session.reach.unread.slice(0, 3).map((u) => home(u.file)).join(', ')}</p>{/if}
      <p class="key">The boxes are only your own ticks. A program can have kept a secret anywhere, so the list is not complete.</p>
    {/if}
  </section>
{/if}

{#if report}
  <section class="sec">
    <header><h3>What was checked</h3></header>
    <p class="lead">{plural(report.checked.projects, 'project')} with a lockfile, {plural(report.checked.installed, 'installed package')} and {plural(report.checked.cached, 'cached one')}{report.matched ? `, against ${report.checked.records?.toLocaleString('en-US') ?? 'the'} malware records` : ''}, and {plural(report.checked.known_traces, 'known startup item, file or process', 'known startup items, files and processes')}.{report.checked.folders.length ? '' : ' No project folder was found. Add yours in Settings.'}</p>
    <p class="lead">Not checked:</p>
    <ul class="missed">{#each report.not_checked as n (n)}<li>{n}</li>{/each}</ul>
    {#if !found}<p class="lead"><b>If you believe you ran something bad, act as if you were hit.</b></p>{/if}
  </section>
{/if}

<style>
  .words { flex: 1 1 380px; min-width: 0; }
  .callout { flex-wrap: wrap; align-items: center; margin: 0 0 18px; }
  .callout .m { flex: 1 1 260px; }
  .hit { margin-bottom: 10px; }
  .row small.path { overflow-wrap: anywhere; }
  .rankname { margin: 14px 0 6px; font-weight: 500; }
  label.row { align-items: flex-start; }
  label.row input { margin-top: 4px; }
  .done b { color: var(--text-3); }
  .steps label { display: flex; align-items: center; gap: 8px; }
  .steps :global(.code) { margin-bottom: 8px; }
  .missed { margin: 4px 0 12px 18px; color: var(--text-2); }
</style>
