<script module lang="ts">
  // Kept while other screens are open. Each start of the app begins with what is most likely to matter.
  let all = $state(false);
  let every = $state(false);
</script>

<script lang="ts">
  import { ask, explain, type Feed, type FeedDay } from './api';
  import Exploited from './Exploited.svelte';
  import Icon from './Icon.svelte';
  import Level from './Level.svelte';
  import Name from './Name.svelte';
  import Seg from './Seg.svelte';
  import { app, go, link } from './state.svelte';
  import { ago, level, names, plural } from './text';
  import { dayName, dayShort } from './days';

  /** What is shown of a day, and of what concerns this Mac, before it is unfolded. */
  const FIRST = 5;

  let data = $state<Feed | null>(null);
  let problem = $state('');
  /** What was unfolded, by the day and what of it. */
  let open = $state<Record<string, boolean>>({});

  // Downloads change things all the time. These two say that there may be something else to tell.
  const reports = $derived(app.data?.status.advisories);
  const found = $derived(app.data?.problems);
  $effect(() => {
    const question = { ecosystem: app.ecosystem === 'all' ? null : app.ecosystem, all, every };
    void reports, found;
    let current = true;
    void ask<Feed>('feed', question)
      .then((answer) => { if (current) { data = answer; problem = ''; } })
      .catch((e) => { if (current) problem = explain(e); });
    return () => { current = false; };
  });

  const amount = (d: FeedDay) => d.rows.length + d.not_shown;
  const show = (ecosystem: string, name: string, version = '', advisory = '') => (app.details = { ecosystem, package: name, version, advisory });
</script>

<div class="filters">
  {#if app.ecosystem === 'all'}<Seg label="Which ecosystems" value={all} options={[[false, 'My ecosystems'], [true, 'All']]} pick={(v) => (all = v)} />{/if}
  <Seg label="Which ratings" value={every} options={[[false, 'High and critical'], [true, 'All ratings']]} pick={(v) => (every = v)} />
  {#if data?.checked}<span>Updated {ago(data.checked, app.data?.now ?? Math.floor(Date.now() / 1000))}</span>{/if}
</div>

{#if data}
  <section class="sec">
    <header><h3>Affects you</h3><span>New this week, whatever the rating</span></header>
    <div class="card" class:danger={data.you.length}>
      {#each open.you ? data.you : data.you.slice(0, FIRST) as y (`${y.ecosystem} ${y.package} ${y.version} ${y.advisory}`)}
        <button class="row" onclick={() => show(y.ecosystem, y.package, y.version, y.advisory)}>
          <span class="eco">{y.name}</span>
          <span class="m"><b><Name text={y.package} /></b><small>You use {y.version} in {names(y.projects)} · {y.fixed_in ? `fixed in ${y.fixed_in}` : y.malware ? 'remove it' : 'no fix yet'}</small></span>
          {#if y.exploited}<Exploited />{/if}<Level level={level(y)} />
        </button>
      {:else}<p class="empty">Nothing new is about a package your projects use.</p>{/each}
      {#if data.you.length > FIRST && !open.you}<button class="row fold" onclick={() => (open.you = true)}>Show all {data.you.length}</button>{/if}
    </div>
    {#if data.older}<p class="key"><button class="text" onclick={() => go('packages', '', 'problem')}>{plural(data.older, 'older problem is', 'older problems are')} in your packages too</button></p>{/if}
  </section>

  {#each data.days as d (d.day)}
    <section class="sec">
      <header><h3>{dayName(d.day, data.today, data.yesterday)}</h3><small>{dayShort(d.day)}</small>{#if amount(d)}<span>{plural(amount(d), 'package')}</span>{/if}</header>
      <div class="card">
        {#each open[d.day] ? d.rows : d.rows.slice(0, FIRST) as r (`${r.ecosystem} ${r.package}`)}
          <button class="row" onclick={() => show(r.ecosystem, r.package, '', r.advisory)}>
            <span class="eco">{r.name}</span>
            <span class="m"><b><Name text={r.package} /></b><small class="path">{r.summary || 'No short description'}{r.more ? ` (+${r.more} more)` : ''}</small></span>
            {#if r.exploited}<Exploited />{/if}<Level level={level({ ...r, malware: false })} />
          </button>
        {/each}
        {#if d.rows.length > FIRST}
          <button class="row fold" aria-expanded={!!open[d.day]} onclick={() => (open[d.day] = !open[d.day])}>
            {open[d.day] ? 'Show fewer' : `Show ${d.rows.length - FIRST} more`}{open[d.day] && d.not_shown ? `. ${plural(d.not_shown, 'package')} more can be found with the search.` : ''}
          </button>
        {/if}
        {#each d.malware as m (m.ecosystem)}
          {@const key = `${d.day} ${m.ecosystem}`}
          <button class="row" aria-expanded={!!open[key]} onclick={() => (open[key] = !open[key])}>
            <span class="eco">{m.name}</span>
            <span class="m"><b>{plural(m.n, 'malicious package')}</b><small>Blocked if you try to download one</small></span>
            <Level level="malware" /><Icon name="chev" size={14} tone="dim" />
          </button>
          {#if open[key]}
            {#each m.some as n (n)}<button class="row inner" onclick={() => show(m.ecosystem, n)}><span class="m"><Name text={n} /></span></button>{/each}
            {#if m.n > m.some.length}<p class="row inner more-names">And {plural(m.n - m.some.length, 'other')}. The search finds each by name.</p>{/if}
          {/if}
        {/each}
        {#if d.exploited.length}
          {@const key = `${d.day} exploited`}
          <button class="row" aria-expanded={!!open[key]} onclick={() => (open[key] = !open[key])}>
            <span class="eco">Other</span>
            <span class="m"><b>{plural(d.exploited.length, 'problem')} in other software, being exploited</b><small class="path">Added to CISA’s list: {d.exploited.map((e) => e.product).join(', ')}</small></span>
            <Exploited /><Icon name="chev" size={14} tone="dim" />
          </button>
          {#if open[key]}
            {#each d.exploited as e (e.cve)}
              <button class="row inner" title="Read the report" onclick={() => link(e.url)}><span class="m"><b>{e.vendor} {e.product}</b><small>{e.name}</small></span><Icon name="open" size={14} tone="dim" /></button>
            {/each}
          {/if}
        {/if}
        {#if d.hidden}<button class="row fold quiet" onclick={() => (every = true)}>{plural(d.hidden, 'report')} rated lower or not rated. Show all ratings</button>{/if}
      </div>
    </section>
  {:else}
    <div class="card"><p class="empty">Nothing was reported in the last 7 days for what is chosen here.</p></div>
  {/each}
{:else if problem}<div class="card"><p class="empty">{problem}</p></div>
{:else}<div class="card"><p class="empty">Looking…</p></div>{/if}

<style>
  .filters { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 22px; }
  .filters > span { margin-left: auto; color: var(--text-3); font-size: 12.5px; }
  .sec > header small { color: var(--text-3); font-size: 12.5px; }
  .fold { justify-content: center; min-height: 40px; color: var(--text-2); font-size: 12.5px; font-weight: 500; }
  .fold.quiet { font-weight: 400; color: var(--text-3); }
  .more-names { min-height: 40px; color: var(--text-3); font-size: 12.5px; }
  .row + :global(.row) { border-top: 1px solid var(--line); }
  .text { color: var(--text-2); font-size: 12.5px; text-decoration: underline; text-underline-offset: 3px; }
</style>
