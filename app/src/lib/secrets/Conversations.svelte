<script lang="ts">
  // Secrets that agents read, ran or were told. Nothing is read until a person asks.
  import type { Leak } from '../api';
  import Icon from '../Icon.svelte';
  import Level from '../Level.svelte';
  import { app, copy, fail } from '../state.svelte';
  import { clock, home, own, plural } from '../text';
  import { found, look, remove, removed, session } from './leaks.svelte';
  import * as store from './store';

  const data = $derived(found());
  let hidden = $state.raw(store.hiddenLeaks());
  const open = $derived((data?.leaks ?? []).filter((l) => !hidden.includes(l.id)));
  const marked = $derived((data?.leaks ?? []).filter((l) => hidden.includes(l.id)));
  function mark(ids: string[]) { hidden = ids; store.rememberHiddenLeaks(ids); }

  const head = $derived(!data ? (session.error ? 'Conversations could not be looked through.' : 'Looking through conversations…')
    : open.length ? `${plural(open.length, 'secret')} ${open.length === 1 ? 'is' : 'are'} in your conversations with agents.`
    : data.leaks.length ? 'Nothing left to replace.' : 'No secrets found in your conversations.');
  const lead = $derived(!data ? (session.error || 'Reading what was said. Nothing is sent.')
    : `${open.length ? 'Each was sent to the model’s provider and is still on this Mac. Replace it where it was issued. ' : ''}${plural(data.files, 'file')} looked through.`);
  function ask(l: Leak) {
    app.sheet = {
      title: `Remove ${l.title} from your conversations?`,
      text: 'It is overwritten with * in every conversation and copy that holds it. No copy is kept, so this can’t be undone.',
      steps: [
        'This does not take back what was sent to the model’s provider. Replace the secret where it was issued.',
        l.still_in ? `It stays in ${home(l.still_in.file)}. Move it out of the file as shown under “In files”.` : 'Files other than conversations are not changed.',
        'Quit your agents first. One that is running may still hold it, and write it down again.',
      ],
      button: 'Remove', bad: true, done: () => remove(l),
    };
  }
  const said = (l: Leak) => [`in ${plural(l.conversations, 'conversation')}`, plural(l.times, 'time'), l.spots[0]?.day && `last on ${l.spots[0].day}`].filter(Boolean).join(' · ');
</script>

{#if !session.looked}
  <div class="head"><div><h1>Secrets in conversations</h1><p class="lead">What an agent reads, runs or is told is kept on this Mac, passwords and tokens included.</p></div></div>
  <div class="card first">
    <p>Looked at are the conversations of Claude Code, Codex, Copilot CLI, Gemini CLI, Cursor, opencode and Zed, with what was pasted and the copies kept of files. A secret is told by its form, or because it lies in one of your files.</p>
    <ul>
      <li><Icon name="check" size={16} /><span>Only where a secret is and what kind it is are kept, until you quit Guardian Shield. Never the secret itself.</span></li>
      <li><Icon name="check" size={16} /><span>Nothing is sent. A file is only changed if you ask to remove a secret.</span></li>
      <li><Icon name="check" size={16} /><span>Agents can’t ask for this list.</span></li>
    </ul>
    <button class="btn primary" onclick={() => look()}><Icon name="search" size={15} />Look through conversations</button>
  </div>
{:else}
  <div class="head">
    <div class="words" aria-live="polite"><h1>{head}</h1><p class="lead">{lead}</p></div>
    {#if data && !session.busy}<span class="tag">Looked at {clock(session.at)}</span>{/if}
    <button class="btn sm" aria-busy={session.busy} onclick={() => look()}>{session.busy ? 'Looking…' : session.error ? 'Try again' : 'Look again'}</button>
  </div>
  {#each open as l (l.id)}
    <article class="card leak">
      <div class="top"><h2>{l.title}{#if l.hint.length > 1} <code>{l.hint}</code>{/if}</h2><Level level={l.severity} /></div>
      <p class="about">{said(l)}</p>
      {#if l.still_in}<p class="about">Also still in <code>{home(l.still_in.file)}</code>, line {l.still_in.line} (<code>{l.still_in.key}</code>).</p>{/if}
      <details>
        <summary>Where it is</summary>
        {#each l.spots as s (s.file + s.line)}
          <div class="row">
            <span class="m"><b>{[s.folder && own(s.folder), s.agent, s.day].filter(Boolean).join(' · ')}</b><small>{home(s.file)}{s.line ? `, line ${s.line}` : ''}</small></span>
            <button class="btn sm" aria-label="Copy the path of {home(s.file)}" onclick={() => copy(s.file, 'Path').catch(fail)}><Icon name="copy" size={14} />Copy path</button>
          </div>
        {/each}
        {#if l.spots.length === 20}<p class="about">The newest are listed.</p>{/if}
      </details>
      <div class="more"><span class="m"><small>Replace it where it was issued.</small></span><button class="btn sm danger" disabled={session.busy} onclick={() => ask(l)}>Remove from conversations</button></div>
      <div class="more"><span class="m"><small>A test key or a made-up value?</small></span><button class="btn sm" aria-label="{l.title} {l.hint} is not a secret" onclick={() => mark([...hidden, l.id])}>This is not a secret</button></div>
    </article>
  {/each}
  {#if removed().length}
    <details class="card aside" open>
      <summary>{plural(removed().length, 'secret')} removed, still to be replaced</summary>
      {#each removed() as l (l.id)}
        <div class="row"><span class="m"><b>{l.title} {l.hint.length > 1 ? l.hint : ''}</b><small>{said(l)}</small></span></div>
      {/each}
    </details>
  {/if}
  {#if marked.length}
    <details class="card aside">
      <summary>{plural(marked.length, 'finding')} marked as not a secret</summary>
      {#each marked as l (l.id)}
        <div class="row"><span class="m"><b>{l.title} {l.hint}</b><small>{said(l)}</small></span><button class="btn sm" aria-label="Undo for {l.title} {l.hint}" onclick={() => mark(hidden.filter((h) => h !== l.id))}>Undo</button></div>
      {/each}
    </details>
  {/if}
  {#if data?.unread.length}
    <details class="card aside">
      <summary>{plural(data.unread.length, 'file')} could not be read</summary>
      {#each data.unread as u (u.file)}
        <div class="row"><span class="m"><b>{home(u.file)}</b><small>{u.why}</small></span></div>
      {/each}
    </details>
  {/if}
{/if}

<style>
  .words { flex: 1 1 380px; min-width: 0; }
  .first { display: grid; justify-items: start; gap: 16px; max-width: 620px; padding: 22px; }
  .first p { text-wrap: pretty; }
  ul { display: grid; gap: 8px; list-style: none; color: var(--text-2); }
  li { display: flex; gap: 10px; }
  li :global(.ico) { margin-top: 2px; color: var(--text-3); }
  .leak, .aside { margin-top: 14px; }
  .leak { padding: 14px 16px; }
  .top { display: flex; align-items: flex-start; justify-content: space-between; gap: 10px; }
  h2, .about, .row b, .row small { overflow-wrap: anywhere; }
  h2 { min-width: 0; font-size: 15px; }
  h2 code { margin-left: 8px; font-weight: 400; }
  .about { margin-top: 4px; color: var(--text-2); font-size: 13px; }
  summary { padding: 8px 0; color: var(--text-2); font-size: 13px; cursor: pointer; }
  .aside summary { padding: 11px 16px; }
  .aside summary:hover { background: var(--hover); }
  summary:focus-visible { outline-offset: -2px; }
  .leak .row { padding-inline: 0; }
  .row { border-top: 1px solid var(--line); }
  .more { flex-wrap: wrap; margin-top: 6px; }
</style>
