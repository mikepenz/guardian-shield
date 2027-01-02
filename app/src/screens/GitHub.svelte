<script lang="ts">
  // GitHub is not asked until a person wants it. What is found stays until the app quits, the list of repositories longer.
  import { explain } from '../lib/api';
  import FirstLook from '../lib/github/FirstLook.svelte';
  import { count, QUESTIONS, weight } from '../lib/github/list';
  import Report from '../lib/github/Report.svelte';
  import { audit, failed, list, listed, pick, picked, report, session, stop } from '../lib/github/session.svelte';
  import Icon from '../lib/Icon.svelte';
  import { app } from '../lib/state.svelte';
  import { moment, plural } from '../lib/text';

  let search = $state('');
  let others = $state(false), open = $state(false);
  const repos = $derived(listed() ?? []);
  const shown = $derived(repos.filter((r) => (others || (!r.fork && !r.archived)) && !(open && r.private) && r.name.toLowerCase().includes(search.trim().toLowerCase())));
  // Worst first once the checking is done. While it runs, nothing moves under the pointer.
  let order = $state.raw<string[]>([]);
  $effect(() => { if (!session.running) order = [...repos].sort((a, b) => weight(report(b.name)) - weight(report(a.name))).map((r) => r.name); });
  const rows = $derived([...shown].sort((a, b) => order.indexOf(a.name) - order.indexOf(b.name)));
  const current = $derived(rows.find((r) => r.name === app.chosen) ?? rows[0]);
  /** Picks that are still there. */
  const chosen = $derived(picked().filter((name) => repos.some((r) => r.name === name)));
  const all = $derived(shown.length > 0 && shown.every((r) => chosen.includes(r.name)));
  const checked = $derived(repos.flatMap((r) => report(r.name) ?? []));

  const head = $derived.by<[string, string]>(() => {
    if (session.error) return [listed() ? 'The list could not be reloaded.' : 'Your repositories could not be listed.', explain(session.error)];
    if (!listed()) return ['Asking GitHub…', 'Listing the repositories that you own.'];
    if (!checked.length) return [`${plural(repos.length, 'repository', 'repositories')}.`, 'Pick the ones to check. Nothing on GitHub is changed.'];
    const bad = checked.filter((r) => count(r, 'bad')).length, weak = checked.filter((r) => !count(r, 'bad') && count(r, 'weak')).length;
    const of = plural(checked.length, 'repository', 'repositories');
    if (bad) return [`${bad} of ${of} ${bad === 1 ? 'is' : 'are'} not safe.`, weak ? `${weak} more could be safer.` : 'Start with the first one.'];
    if (weak) return [`${weak} of ${of} could be safer.`, 'Nothing is wide open.'];
    return [`Nothing to change in ${of}.`, 'Some settings still need a look by hand.'];
  });

  const toggle = (name: string) => pick(chosen.includes(name) ? chosen.filter((n) => n !== name) : [...chosen, name]);
  const toggleAll = () => {
    const names = shown.map((r) => r.name);
    pick(all ? chosen.filter((n) => !names.includes(n)) : [...new Set([...chosen, ...names])]);
  };
  function check() {
    app.chosen = '';
    void audit(chosen);
  }
</script>

{#snippet state(name: string)}
  {@const found = report(name)}
  {#if failed(name)}<span class="st held">Not checked</span>
  {:else if found}
    {#if count(found, 'bad')}<span class="st bad">{count(found, 'bad')} not safe</span>
    {:else if count(found, 'weak')}<span class="st held">{count(found, 'weak')} to change</span>
    {:else}<span class="st ok">Good</span>{/if}
  {/if}
{/snippet}

{#if !session.looked}
  <FirstLook look={list} />
{:else}
  <div class="head">
    <div class="words" aria-live="polite"><h1>{head[0]}</h1><p class="lead">{head[1]}</p></div>
    {#if session.at && !session.busy}<span class="tag">Listed {moment(session.at, Date.now() / 1000)}</span>{/if}
    <button class="btn sm" aria-busy={session.busy} disabled={session.running} onclick={list}>{session.busy ? 'Asking…' : session.error ? 'Try again' : 'Reload list'}</button>
  </div>
  {#if session.stopped}<div class="callout held"><Icon name="warn" /><span>{explain(session.stopped)}</span></div>{/if}
  {#if listed()}
    <div class="bar">
      <label class="search"><Icon name="search" size={15} /><input type="search" placeholder="Find a repository" aria-label="Find a repository" bind:value={search} /></label>
      <label class="others"><input type="checkbox" bind:checked={open} />Public only</label>
      <label class="others"><input type="checkbox" bind:checked={others} />Forks and archived</label>
      <button class="btn sm ghost" disabled={!shown.length} onclick={toggleAll}>{all ? 'Select none' : `Select all ${shown.length}`}</button>
      <span class="sp"></span>
      {#if session.running}
        <span class="tag" aria-live="polite">Checked {session.done} of {session.total}</span>
        <button class="btn sm" onclick={stop}>Stop</button>
      {:else}
        {#if chosen.length * QUESTIONS > 500}<span class="tag">About {(chosen.length * QUESTIONS).toLocaleString('en-US')} of GitHub’s 5,000 questions an hour</span>{/if}
        <button class="btn sm primary" disabled={!chosen.length} onclick={check}>{chosen.length ? `Check ${plural(chosen.length, 'repository', 'repositories')}` : 'Check'}</button>
      {/if}
    </div>
    {#if current}
      <div class="split">
        <ul class="card list" aria-label="Repositories">
          {#each rows as r (r.name)}
            <li class="repo" class:on={r.name === current.name}>
              <input type="checkbox" aria-label="Check {r.name}" checked={chosen.includes(r.name)} onchange={() => toggle(r.name)} />
              <button aria-current={r.name === current.name ? 'true' : undefined} onclick={() => (app.chosen = r.name)}>
                <span class="name">{r.name.split('/')[1]}</span>
                {@render state(r.name)}
              </button>
            </li>
          {/each}
        </ul>
        {#key current.name}<div class="detail"><Report repo={current} /></div>{/key}
      </div>
    {:else}
      <div class="card"><p class="empty">{repos.length ? 'No repository fits.' : 'You own no repositories.'}</p></div>
    {/if}
  {/if}
{/if}

<style>
  .words { flex: 1 1 380px; min-width: 0; }
  .others { display: flex; align-items: center; gap: 6px; color: var(--text-2); font-size: 13px; }
  input[type='checkbox'] { accent-color: var(--accent); }
  .list { margin: 0; padding: 0; list-style: none; }
  .repo { display: flex; align-items: center; gap: 10px; padding-left: 14px; }
  .repo + .repo { border-top: 1px solid var(--line); }
  .repo.on { background: var(--press); }
  .repo button { display: flex; flex: 1; align-items: center; justify-content: space-between; gap: 10px; min-width: 0; min-height: 44px; padding: 8px 14px 8px 0; }
  .repo button:focus-visible { outline-offset: -2px; }
  .name { min-width: 0; font-weight: 500; overflow-wrap: anywhere; }
</style>
