<script lang="ts">
  import Name from '../lib/Name.svelte';
  import { ask, last, type Packages } from '../lib/api';
  import Exploited from '../lib/Exploited.svelte';
  import Icon from '../lib/Icon.svelte';
  import Level from '../lib/Level.svelte';
  import Pick from '../lib/Pick.svelte';
  import Seg from '../lib/Seg.svelte';
  import { app } from '../lib/state.svelte';
  import { folder, home, level, names, span } from '../lib/text';

  let search = $state('');
  const or = (v: string) => (v === 'all' ? null : v);
  // Besides a path, the project is 'all', which leaves archived ones out, or 'every'.
  const one = () => (app.project === 'all' || app.project === 'every' ? null : app.project);
  const asked = () => ({ search, ecosystem: or(app.ecosystem), project: one(), state: app.filter, archived: app.project === 'every' });
  // What was shown last time is there at once, and the new answer replaces it.
  let data = $state<Packages | null>(last('packages', asked()));
  $effect(() => {
    void app.version;
    const question = asked();
    let current = true;
    // Waits for the end of a word.
    const timer = setTimeout(async () => {
      const answer = await ask<Packages>('packages', question).catch(() => null);
      if (current && answer) data = answer;
    }, search ? 120 : 0);
    return () => { current = false; clearTimeout(timer); };
  });
  const STATES: [string, string][] = [['all', 'All'], ['problem', 'Known problems'], ['waiting', 'Waiting'], ['blocked', 'Blocked']];
  const aside = $derived(data?.projects.some((p) => p.archived) || app.project === 'every');
  const projects = $derived([...(aside ? [{ id: 'every', name: 'All projects', note: 'Also the archived ones' }] : []),
    ...(data?.projects ?? []).map((p) => ({ id: p.path, name: folder(p.path), note: p.archived ? `Archived, ${home(p.path)}` : home(p.path), n: p.n }))]);
  const filtered = $derived(!!search || app.filter !== 'all' || app.ecosystem !== 'all' || app.project !== 'all');
  const COMPARED = { matches: 'Matches', differs: 'File differs', 'no-checksum': 'Not checkable', unchecked: 'Not compared' };
  function reset() { search = ''; Object.assign(app, { filter: 'all', ecosystem: 'all', project: 'all' }); }
</script>

<div class="head"><div><h1>Packages</h1><p class="lead">Everything your projects have used, checked against new reports.</p></div></div>
<div class="bar">
  <label class="search"><Icon name="search" size={15} /><input type="search" placeholder="Find a package" aria-label="Search packages" bind:value={search} /></label>
  <Pick label="Project" all={aside ? 'Active projects' : 'All projects'} value={app.project} options={projects} pick={(id) => (app.project = id)} />
  <Pick label="Ecosystem" all="All ecosystems" value={app.ecosystem} options={data?.ecosystems ?? []} pick={(id) => (app.ecosystem = id)} />
  <span class="sp"></span>
  <Seg label="State" value={app.filter} options={STATES} pick={(id) => (app.filter = id)} />
</div>
{#if data}
  <div class="card">
    {#each data.packages as p}
      <button class="row" onclick={() => (app.details = { ecosystem: p.ecosystem, package: p.package, version: p.version, project: one() ?? undefined })}>
        <span class="eco">{p.name}</span>
        <span class="m"><b><Name text={p.package} short /></b><small>{p.version} · {names(p.projects)}{(p.problems ?? 0) > 1 ? `, ${p.problems} known problems` : ''}{p.moved && p.state !== 'ok' ? ', version moved' : ''}</small></span>
        {#if p.state === 'problem'}
          <span class="tag">{p.fixed_in ? `Update to ${p.fixed_in}` : 'No full fix yet'}</span>{#if p.exploited}<Exploited />{/if}<Level level={level(p)} />
        {:else if p.state === 'waiting'}<span class="st held">{p.allowed_at ? `${span(p.allowed_at - app.data!.now)} left` : p.why === 'other-signer' ? 'New key' : p.why ? 'Not signed' : 'No date'}</span>
        {:else if p.state === 'blocked'}<span class="st bad">{p.reason === 'malware' ? 'Malware blocked' : 'Blocked'}</span>
        {:else if p.moved}<span class="st held">Moved</span>
        {:else if p.check}<span class="st" class:held={p.check === 'differs'}>{COMPARED[p.check]}</span>
        {:else if p.unversioned}<span class="st">No version</span>
        {:else}<span class="st">Fine</span>{/if}
        <Icon name="chev" size={14} tone="dim" />
      </button>
    {:else}
      <div class="empty"><p>{filtered ? 'No packages match.' : 'Nothing here yet.'}</p>{#if filtered}<button class="btn sm" style="margin-top:12px" onclick={reset}>Clear filters</button>{/if}</div>
    {/each}
  </div>
  {#if data.total > data.packages.length}<p class="key">Showing {data.packages.length} of {data.total.toLocaleString('en-US')}. Search or filter to find the others.</p>{/if}
{/if}
