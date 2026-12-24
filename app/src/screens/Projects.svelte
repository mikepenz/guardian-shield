<script lang="ts">
  import { ask, call, type Import as Found, type Project } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Import from '../lib/Import.svelte';
  import Pick from '../lib/Pick.svelte';
  import Seg from '../lib/Seg.svelte';
  import { act, app, copy, go } from '../lib/state.svelte';
  import { ago, date, home, known, own, plural, relation, tone } from '../lib/text';

  let projects = $state<Project[] | null>(null);
  $effect(() => {
    void app.version;
    void ask<{ projects: Project[] }>('projects').then((a) => (projects = a.projects)).catch(() => {});
  });
  let search = $state(''), only = $state<'all' | 'fix'>('all'), removed = $state(false);
  /** Shown until someone looked for existing projects once. */
  let fresh = $state(false);
  void call<Found>('import_state').then((i) => (fresh = !i?.at)).catch(() => {});
  const gone = $derived((projects ?? []).filter((p) => p.gone && !p.problems.length).length);
  const shown = $derived((projects ?? []).filter((p) => (removed || !p.gone || p.problems.length) && (only === 'all' || p.problems.length)
    && `${own(p.path)} ${relation(p.path)} ${p.path} ${p.ecosystems.join(' ')}`.toLowerCase().includes(search.trim().toLowerCase())));
  /** Every project, followed by its worktrees and scratch folders. */
  const rows = $derived.by(() => {
    const all = shown, of = (p: Project) => known(p.path)?.part_of ?? '', top = all.filter((p) => !all.some((o) => o.path === of(p)));
    // A project is as recent as the last thing that happened in any of its folders.
    return top.map((p) => { const inner = all.filter((c) => of(c) === p.path); return { p, inner, last: Math.max(p.last, ...inner.map((c) => c.last)) }; })
      .sort((a, b) => b.last - a.last).flatMap((g) => [{ p: g.p, inner: false }, ...g.inner.map((c) => ({ p: c, inner: true }))]);
  });
  /** Known malware keeps a project past its date. */
  const deleted = (p: Project) => (p.kept_until && p.kept_until > (app.data?.now ?? Date.now() / 1000) ? `Folder deleted, kept until ${date(p.kept_until)}` : 'Folder was deleted');
  const current = $derived(shown.find((p) => p.path === app.chosen) ?? rows[0]?.p);
  /** The project whose name is being changed. */
  let editing = $state(''), title = $state(''), part = $state('all');
  function edit(path: string) { const f = known(path); editing = path; title = f?.name ?? ''; part = f?.part_of || 'all'; }
  async function save() {
    const part_of = part === 'all' ? '' : part;
    if (await act('Saved', 'name-project', { path: editing, name: title, ...(part_of !== (known(editing)?.part_of ?? '') && { part_of }) })) editing = '';
  }
  /** What a project can belong to: every other one that does not belong to something itself. */
  const owners = $derived([...new Set([...(projects ?? []).map((p) => p.path), ...(app.data?.folders ?? []).map((f) => f.part_of)])]
    .filter((p) => p && p !== editing && !known(p)?.part_of).map((p) => ({ id: p, name: own(p), note: home(p) })));
  const parent = $derived(projects?.some((p) => known(p.path)?.part_of === editing) ?? false);
  const prompt = (p: Project) => `Fix the known problems in the packages of ${p.path}. Guardian Shield found:\n${p.problems.map((v) => `- ${v.package} ${v.version} (${v.ecosystem}, ${v.advisory}, ${v.severity}): ${v.fixed_in ? `fixed in ${v.fixed_in}` : 'no fixed version yet'}`).join('\n')}\nUpdate to a fixed version, run the tests, and check again with the list_vulnerabilities tool of Guardian Shield. If a version is refused because it is too new, use the oldest one that has the fix.`;
</script>

<div class="head"><div><h1>Projects</h1><p class="lead">Which project uses what, and what to fix first.</p></div></div>
{#if fresh && projects}<section class="sec"><Import /></section>{/if}
{#if projects && projects.length > 5}
  <div class="bar">
    <label class="search"><Icon name="search" size={15} /><input type="search" placeholder="Find a project" aria-label="Find a project" bind:value={search} /></label><span class="sp"></span>
    <Seg label="Which projects" value={only} options={[['all', 'All'], ['fix', 'To fix']]} pick={(v) => (only = v as 'all' | 'fix')} />
  </div>
{/if}
{#if projects && current}
  <div class="split">
    <div><div class="card" role="listbox" aria-label="Projects">
      {#each rows as { p, inner } (p.path)}
        <button class="row" class:inner role="option" aria-selected={p === current} onclick={() => (app.chosen = p.path)}>
          <span class="m"><b>{own(p.path)}</b>{#if relation(p.path)}<small>{relation(p.path)}</small>{/if}<small>{p.ecosystems.join(', ')}, {plural(p.packages, 'package')}</small><small>{p.gone ? deleted(p) : `Active ${ago(p.last, app.data?.now ?? p.last)}`}</small></span>
          {#if p.problems.length}<span class="st {p.problems.some((v) => v.malware) ? 'bad' : 'held'}">{p.problems.length} to fix</span>{/if}
        </button>
      {/each}
    </div>{#if gone}<button class="btn sm ghost" onclick={() => (removed = !removed)}>{removed ? 'Hide' : 'Show'} {plural(gone, 'deleted folder')}</button>{/if}</div>
    <div>
      {#if editing === current.path}
        <form class="card naming" onsubmit={(e) => { e.preventDefault(); void save(); }}>
          <!-- svelte-ignore a11y_autofocus -->
          <label class="confirm"><span>Name</span><input autofocus maxlength="60" placeholder={current.path.split('/').pop()} autocomplete="off" spellcheck="false" bind:value={title} onkeydown={(e) => e.key === 'Escape' && (editing = '')} /></label>
          {#if !parent}<div class="confirm"><span>Belongs to</span><Pick label="Belongs to" all="No other project" value={part} options={owners} pick={(id) => (part = id)} /></div>{/if}
          <div class="acts"><button class="btn sm primary">Save</button><button type="button" class="btn sm ghost" onclick={() => (editing = '')}>Cancel</button></div>
        </form>
      {:else}
        <div class="titled"><h2>{own(current.path)}</h2><button class="icon" title="Change name" aria-label="Change the name of {own(current.path)}" onclick={() => edit(current.path)}><Icon name="edit" size={16} /></button></div>
      {/if}
      <p class="lead path">{home(current.path)}</p>
      {#if relation(current.path)}<p class="key">{relation(current.path)}</p>{/if}
      <div class="acts" style="margin:14px 0 22px"><button class="btn sm" onclick={() => go('packages', '', 'all', 'all', current.path)}><Icon name="packages" size={14} />{plural(current.packages, 'package')}</button></div>
      {#if current.problems.length}
        <section class="sec">
          <header><h3>Known problems</h3></header>
          <div class="card">
            {#each current.problems as v}
              <button class="row" onclick={() => (app.details = { ecosystem: v.ecosystem, package: v.package, version: v.version })}><span class="m"><b>{v.package} <span class="tag">{v.version}</span></b><small>{v.fixed_in ? `Update to ${v.fixed_in}` : 'No fixed version yet'}, {v.advisory}</small></span><span class="st {tone(v)}">{v.malware ? 'Malware' : v.severity === 'Unknown' ? 'Not rated' : v.severity}</span></button>
            {/each}
          </div>
        </section>
        <button class="btn primary" onclick={() => copy(prompt(current), 'Prompt')}><Icon name="copy" size={15} />Copy prompt for an agent</button>
      {:else}<p>Nothing to fix.</p>{/if}
    </div>
  </div>
{:else if projects}
  <div class="card"><p class="empty">{projects.length ? 'No project fits.' : 'Projects show up here after their first download.'}</p></div>{#if gone && !removed}<button class="btn sm ghost" onclick={() => (removed = true)}>Show {plural(gone, 'deleted folder')}</button>{/if}
{/if}
