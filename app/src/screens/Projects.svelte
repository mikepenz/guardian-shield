<script lang="ts">
  import Name from '../lib/Name.svelte';
  import { tick } from 'svelte';
  import { ask, call, last, type Import as Found, type Problem, type Project } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Import from '../lib/Import.svelte';
  import Level from '../lib/Level.svelte';
  import Pick from '../lib/Pick.svelte';
  import Problems from '../lib/project/Problems.svelte';
  import Seg from '../lib/Seg.svelte';
  import { act, app, fail, go } from '../lib/state.svelte';
  import { ago, compare, date, home, known, own, plural, relation, split, worst } from '../lib/text';

  let projects = $state<Project[] | null>(last<{ projects: Project[] }>('projects')?.projects ?? null);
  $effect(() => {
    void app.version;
    void ask<{ projects: Project[] }>('projects').then((a) => (projects = a.projects)).catch(() => {});
  });
  let search = $state(''), only = $state<'all' | 'fix'>('all'), removed = $state(false), archived = $state(false);
  const ORDERS = [{ id: 'active', name: 'Last active' }, { id: 'severe', name: 'Most severe' }];
  let order = $state(remembered());
  function remembered() { try { return localStorage.getItem('projects-order') === 'severe' ? 'severe' : 'active'; } catch { return 'active'; } }
  let list: HTMLDivElement | undefined = $state();
  function sort(id: string) {
    order = id;
    try { localStorage.setItem('projects-order', id); } catch {}
    if (list) list.scrollTop = 0;
  }
  /** A project stays where it is being worked on, also once nothing is left that keeps it in the list. */
  let kept = $state('');
  /** Shown until someone looked for existing projects once. */
  let fresh = $state(false);
  void call<Found>('import_state').then((i) => (fresh = !i?.at)).catch(() => {});
  const gone = $derived((projects ?? []).filter((p) => p.gone && !p.problems.length && !p.archived).length);
  const aside = $derived((projects ?? []).filter((p) => p.archived).length);
  const shown = $derived((projects ?? []).filter((p) => ((p.path === kept && p.path === app.chosen) || (p.archived ? archived : (removed || !p.gone || p.problems.length) && (only === 'all' || p.problems.length || p.moved?.length)))
    && `${own(p.path)} ${relation(p.path)} ${p.path} ${p.ecosystems.join(' ')}`.toLowerCase().includes(search.trim().toLowerCase())));
  /** Every project, followed by its worktrees and scratch folders. */
  const rows = $derived.by(() => {
    const all = shown, of = (p: Project) => known(p.path)?.part_of ?? '', top = all.filter((p) => !all.some((o) => o.path === of(p)));
    type Sorted = { problems: Problem[]; last: number };
    const by = (a: Sorted, b: Sorted) => (order === 'severe' ? compare(a.problems, b.problems) : 0) || b.last - a.last;
    // A project is as recent as the last thing that happened in any of its folders, and as bad as the worst of them.
    return top.map((p) => {
      const inner = all.filter((c) => of(c) === p.path).sort(by), folders = [p, ...inner];
      return { p, inner, last: Math.max(...folders.map((c) => c.last)), problems: folders.map((c) => c.problems).sort(compare)[0] };
    }).sort(by).flatMap((g) => [{ p: g.p, inner: false }, ...g.inner.map((c) => ({ p: c, inner: true }))]);
  });
  /** Known malware keeps a project past its date. */
  const deleted = (p: Project) => (p.kept_until && p.kept_until > (app.data?.now ?? Date.now() / 1000) ? `Folder deleted, kept until ${date(p.kept_until)}` : 'Folder was deleted');
  const current = $derived(shown.find((p) => p.path === app.chosen) ?? rows[0]?.p);
  // Brings the chosen row into view, also when it was chosen elsewhere, such as in the details of a package.
  const ready = $derived(projects !== null);
  let revealed = '';
  $effect(() => {
    if (!ready || !list || app.chosen === revealed) return;
    revealed = app.chosen;
    void tick().then(() => list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }));
  });
  /** Holds on to the project, without moving the page, before a change that could sort or filter it away. */
  const hold = () => (app.chosen = revealed = kept = current!.path);
  /** The list is one stop for Tab. Arrow keys, Home and End move in it. */
  async function arrows(e: KeyboardEvent) {
    const at = rows.findIndex((r) => r.p === current);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1 }[e.key];
    if (to === undefined || e.metaKey) return;
    e.preventDefault();
    app.chosen = rows[Math.max(0, Math.min(rows.length - 1, to))].p.path;
    await tick();
    list?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  }
  /** The project whose name is being changed. */
  let editing = $state(''), title = $state(''), part = $state('all');
  function edit(path: string) { const f = known(path); editing = path; title = f?.name ?? ''; part = f?.part_of || 'all'; }
  async function save() {
    const part_of = part === 'all' ? '' : part;
    if (await act('Saved', 'name-project', { path: editing, name: title, ...(part_of !== (known(editing)?.part_of ?? '') && { part_of }) })) editing = '';
  }
  /** A part of an archived project is archived with it, so only that project can bring it back. */
  const withOwner = (path: string) => { const of = known(path)?.part_of; return !!of && !!known(of)?.archived; };
  async function archive(path: string, on: boolean) {
    hold();
    await act(on ? 'Archived. Its packages are left out unless you ask for them.' : 'No longer archived', 'archive-project', { path, on });
  }
  /** What a project can belong to: every other one that does not belong to something itself. */
  const owners = $derived([...new Set([...(projects ?? []).map((p) => p.path), ...(app.data?.folders ?? []).map((f) => f.part_of)])]
    .filter((p) => p && p !== editing && !known(p)?.part_of && !projects?.some((q) => q.path === p && q.add_on)).map((p) => ({ id: p, name: own(p), note: home(p) })));
  const parent = $derived(projects?.some((p) => known(p.path)?.part_of === editing) ?? false);
</script>

{#snippet fix(problems: Problem[])}
  <Level level={worst(problems)} title={split(problems)}>{problems.length} to fix<span class="vh">: {split(problems)}</span></Level>
{/snippet}

{#snippet hidden()}
  {#if gone}<button class="btn sm ghost" onclick={() => (removed = !removed)}>{removed ? 'Hide' : 'Show'} {plural(gone, 'deleted folder')}</button>{/if}
  {#if aside}<button class="btn sm ghost" onclick={() => (archived = !archived)}>{archived ? 'Hide' : 'Show'} {aside.toLocaleString('en-US')} archived</button>{/if}
{/snippet}

<div class="head"><div><h1>Projects</h1><p class="lead">Which project uses what, and what to fix first.</p></div></div>
{#if fresh && projects}<section class="sec"><Import /></section>{/if}
{#if projects && projects.length > 1}
  <div class="bar">
    <label class="search"><Icon name="search" size={15} /><input type="search" placeholder="Find a project" aria-label="Find a project" bind:value={search} /></label>
    <Pick label="Sort" icon="sort" value={order} options={ORDERS} pick={sort} />
    <span class="sp"></span>
    <Seg label="Which projects" value={only} options={[['all', 'All'], ['fix', 'To fix']]} pick={(v) => { only = v as 'all' | 'fix'; kept = ''; }} />
  </div>
{/if}
{#if projects && current}
  <div class="split">
    <div><div class="card list" role="listbox" tabindex="-1" aria-label="Projects" bind:this={list} onkeydown={arrows}>
      {#each rows as { p, inner } (p.path)}
        <button class="row" class:inner role="option" aria-selected={p === current} tabindex={p === current ? 0 : -1} onclick={() => (app.chosen = p.path)}>
          <span class="m"><b>{own(p.path)}</b>{#if relation(p.path)}<small>{relation(p.path)}</small>{/if}<small>{p.ecosystems.join(', ')}, {plural(p.packages, p.add_on ?? 'package')}</small><small>{p.archived ? 'Archived' : p.gone ? deleted(p) : `Active ${ago(p.last, app.data?.now ?? p.last)}`}</small></span>
          {#if p.moved?.length}<span class="st held">Moved</span>{/if}
          {#if p.problems.length}{@render fix(p.problems)}{/if}
        </button>
      {/each}
    </div>{@render hidden()}</div>
    {#key current.path}<div class="detail">
      {#if editing === current.path}
        <form class="card naming" onsubmit={(e) => { e.preventDefault(); void save(); }}>
          <!-- svelte-ignore a11y_autofocus -->
          <label class="confirm"><span>Name</span><input autofocus maxlength="60" placeholder={current.path.split('/').pop()} autocomplete="off" spellcheck="false" bind:value={title} onkeydown={(e) => e.key === 'Escape' && (editing = '')} /></label>
          {#if !parent}<div class="confirm"><span>Belongs to</span><Pick label="Belongs to" all="No other project" value={part} options={owners} pick={(id) => (part = id)} /></div>{/if}
          <div class="acts"><button class="btn sm primary">Save</button><button type="button" class="btn sm ghost" onclick={() => (editing = '')}>Cancel</button></div>
        </form>
      {:else}
        <div class="titled"><h2>{own(current.path)}</h2>{#if !current.add_on}<button class="icon" title="Change name" aria-label="Change the name of {own(current.path)}" onclick={() => edit(current.path)}><Icon name="edit" size={16} /></button>{/if}</div>
      {/if}
      <p class="lead path">{current.add_on ? `An editor on this Mac. Its ${current.add_on}s are only looked at after they are installed.` : home(current.path)}</p>
      {#if relation(current.path)}<p class="key">{relation(current.path)}</p>{/if}
      <div class="acts" style="margin:14px 0 22px; align-items:center"><button class="btn sm" onclick={() => go('packages', '', 'all', 'all', current.path)}><Icon name="packages" size={14} />{plural(current.packages, current.add_on ?? 'package')}</button>{#if current.path.startsWith('/') && !current.gone}<button class="btn sm" onclick={() => call('show_folder', { path: current!.path }).catch(fail)}><Icon name="projects" size={14} />Open in Finder</button>{/if}{#if !withOwner(current.path)}<button class="btn sm ghost" title={current.archived ? 'Show it and its packages again' : 'You are done with it: leave it and its packages out of the lists'} onclick={() => archive(current.path, !current.archived)}>{current.archived ? 'Unarchive' : 'Archive'}</button>{/if}{#if current.problems.length}{@render fix(current.problems)}{/if}</div>
      {#if current.moved?.length}
        <section class="sec">
          <header><h3>Versions that moved</h3></header>
          <div class="card">
            {#each current.moved as m (`${m.package} ${m.version}`)}
              <button class="row" onclick={() => { hold(); app.details = { ...m, project: current!.path }; }}><span class="m"><b><Name text={m.package} short /></b><small>{m.version} · Don’t update until its authors explain it</small></span><Icon name="chev" size={14} tone="dim" /></button>
            {/each}
          </div>
        </section>
      {/if}
      <Problems project={current} marking={hold} />
    </div>{/key}
  </div>
{:else if projects}
  <div class="card"><p class="empty">{projects.length ? 'No project fits.' : 'Projects show up here after their first download.'}</p></div>{@render hidden()}
{/if}
