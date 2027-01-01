<script module lang="ts">
  type Shown = 'all' | 'packages' | 'incidents' | 'breaches';
  // Kept while other screens are open. Each start of the app begins with what is most likely to matter.
  let shown = $state<Shown>('all');
  let all = $state(false);
  let every = $state(false);
</script>

<script lang="ts">
  import { ask, explain, last, type Feed, type FeedDay, type FeedRow, type NewsItem } from './api';
  import { dayName, dayShort } from './days';
  import Exploited from './Exploited.svelte';
  import Icon from './Icon.svelte';
  import Level from './Level.svelte';
  import Name from './Name.svelte';
  import NewsRow from './NewsRow.svelte';
  import Seg from './Seg.svelte';
  import { app, go, link } from './state.svelte';
  import { ago, level, names, plural } from './text';

  /** What concerns this Mac before it is unfolded. */
  const FIRST = 5;

  let data = $state<Feed | null>(last<Feed>('feed', { all, every }));
  let problem = $state('');
  /** What was unfolded, by the day and what of it. */
  let open = $state<Record<string, boolean>>({});

  // Downloads change things all the time. These say that there may be something else to tell.
  const reports = $derived(app.data?.status.advisories);
  const found = $derived(app.data?.problems);
  const news = $derived(app.data?.status.news);
  $effect(() => {
    const question = { all, every };
    void reports, found, news;
    let current = true;
    // What was answered before is there at once, while it is worked out again.
    const before = last<Feed>('feed', question);
    if (before) data = before;
    void ask<Feed>('feed', question)
      .then((answer) => { if (current) { data = answer; problem = ''; } })
      .catch((e) => { if (current) problem = explain(e); });
    return () => { current = false; };
  });

  const packages = $derived(shown === 'all' || shown === 'packages');
  const incidents = $derived(shown === 'all' || shown === 'incidents');
  const breaches = $derived(shown === 'all' || shown === 'breaches');
  const isBreach = (n: NewsItem) => n.kind === 'breach' || n.kind === 'accounts';
  const kept = (n: NewsItem) => (isBreach(n) ? breaches : incidents);

  /** The kinds of news of one day, and how many of each show before they are unfolded. */
  const groups = (d: FeedDay) => [
    { key: 'supply', list: incidents ? d.news.filter((n) => n.kind === 'supply-chain') : [], first: shown === 'all' ? 2 : 5, one: 'supply chain attack', many: 'supply chain attacks' },
    { key: 'breach', list: breaches ? d.news.filter(isBreach) : [], first: shown === 'all' ? 2 : 6, one: 'breach', many: 'breaches' },
    { key: 'software', list: incidents ? d.news.filter((n) => n.kind === 'software') : [], first: shown === 'all' ? 0 : 4, one: 'problem in software people run', many: 'problems in software people run' },
  ].filter((g) => g.list.length);
  const rows = (d: FeedDay): FeedRow[] => (packages ? d.rows : []);
  const first = $derived(shown === 'packages' ? 8 : 3);
  const days = $derived((data?.days ?? []).filter((d) => rows(d).length || (packages && d.malware.length) || groups(d).length || (incidents && d.exploited.length) || (packages && d.hidden)));
  const listed = $derived((data?.listed ?? []).filter(kept));
  const you = $derived(packages ? (data?.you ?? []) : []);

  const show = (ecosystem: string, name: string, version = '', advisory = '') => (app.details = { ecosystem, package: name, version, advisory });
  const has = (id: string) => !!data?.feeds.some((f) => f.id === id);
</script>

<div class="filters">
  <Seg label="What to show" value={shown} options={[['all', 'Everything'], ['packages', 'Packages'], ['incidents', 'Incidents'], ['breaches', 'Breaches']]} pick={(v) => (shown = v)} />
  <Seg label="Which ratings" value={every} options={[[false, 'High and critical'], [true, 'All ratings']]} pick={(v) => (every = v)} />
  {#if packages}<Seg label="Packages of which ecosystems" value={all} options={[[false, 'My ecosystems'], [true, 'All']]} pick={(v) => (all = v)} />{/if}
</div>

{#if data}
  {#if !data.feeds.length && shown !== 'packages'}
    <div class="card sec"><button class="row" onclick={() => go('alerts', 'news')}><span class="m"><b>See attacks and breaches here</b><small>Turn on pwn.watch or Have I Been Pwned. Both are off until you do.</small></span><Icon name="chev" size={15} tone="dim" /></button></div>
  {/if}

  <section class="sec">
    <header><h3>For you</h3><span>{data.words.length ? `Your projects, and your list: ${data.words.join(', ')}` : 'Packages your projects use'}</span></header>
    <div class="card" class:danger={you.length || listed.length}>
      {#each open.you ? you : you.slice(0, FIRST) as y (`${y.ecosystem} ${y.package} ${y.version} ${y.advisory}`)}
        <button class="row" onclick={() => show(y.ecosystem, y.package, y.version, y.advisory)}>
          <span class="eco">{y.name}</span>
          <span class="m"><b><Name text={y.package} /></b><small>You use {y.version} in {names(y.projects)} · {y.fixed_in ? `fixed in ${y.fixed_in}` : y.malware ? 'remove it' : 'no fix yet'}</small></span>
          {#if y.exploited}<Exploited />{/if}<Level level={level(y)} />
        </button>
      {/each}
      {#if you.length > FIRST && !open.you}<button class="row fold" onclick={() => (open.you = true)}>Show all {you.length} in your projects</button>{/if}
      {#each open.listed ? listed : listed.slice(0, FIRST) as n (`${n.feed} ${n.key}`)}<NewsRow {n} mine />{/each}
      {#if listed.length > FIRST && !open.listed}<button class="row fold" onclick={() => (open.listed = true)}>Show all {listed.length} on your list</button>{/if}
      {#if !you.length && !listed.length}<p class="empty">Nothing new is about a package your projects use{data.words.length ? ' or a word of your list' : ''}.</p>{/if}
    </div>
    {#if data.older && packages}<p class="key"><button class="text" onclick={() => go('packages', '', 'problem')}>{plural(data.older, 'older problem is', 'older problems are')} in your packages too</button></p>{/if}
  </section>

  {#each days as d (d.day)}
    {@const list = rows(d)}
    <section class="sec">
      <header><h3>{dayName(d.day, data.today, data.yesterday)}</h3><small>{dayShort(d.day)}</small></header>
      <div class="card">
        {#each open[d.day] ? list : list.slice(0, first) as r (`${r.ecosystem} ${r.package}`)}
          <button class="row" onclick={() => show(r.ecosystem, r.package, '', r.advisory)}>
            <span class="eco">{r.name}</span>
            <span class="m"><b><Name text={r.package} /></b><small class="path">{r.summary || 'No short description'}{r.more ? ` (+${r.more} more)` : ''}</small></span>
            {#if r.exploited}<Exploited />{/if}<Level level={level({ ...r, malware: false })} />
          </button>
        {/each}
        {#if list.length > first}
          <button class="row fold" aria-expanded={!!open[d.day]} onclick={() => (open[d.day] = !open[d.day])}>
            {open[d.day] ? 'Show fewer packages' : `${plural(list.length - first, 'more package')}`}{open[d.day] && d.not_shown ? `. ${d.not_shown} more can be found under Look up.` : ''}
          </button>
        {/if}
        {#each groups(d) as g (g.key)}
          {@const key = `${d.day} ${g.key}`}
          {#each open[key] ? g.list : g.list.slice(0, g.first) as n (`${n.feed} ${n.key}`)}<NewsRow {n} />{/each}
          {#if g.list.length > g.first}
            <button class="row fold" aria-expanded={!!open[key]} onclick={() => (open[key] = !open[key])}>
              {open[key] ? `Show fewer ${g.many}` : plural(g.list.length - g.first, g.first ? `more ${g.one}` : g.one, g.first ? `more ${g.many}` : g.many)}
            </button>
          {/if}
        {/each}
        {#each packages ? d.malware : [] as m (m.ecosystem)}
          {@const key = `${d.day} ${m.ecosystem}`}
          <button class="row" aria-expanded={!!open[key]} onclick={() => (open[key] = !open[key])}>
            <span class="eco">{m.name}</span>
            <span class="m"><b>{plural(m.n, 'malicious package')}</b><small>Blocked if you try to download one</small></span>
            <Level level="malware" /><Icon name="chev" size={14} tone="dim" />
          </button>
          {#if open[key]}
            {#each m.some as n (n)}<button class="row inner" onclick={() => show(m.ecosystem, n)}><span class="m"><Name text={n} /></span></button>{/each}
            {#if m.n > m.some.length}<p class="row inner rest">And {plural(m.n - m.some.length, 'other')}. Look up finds each by name.</p>{/if}
          {/if}
        {/each}
        {#if incidents && d.exploited.length}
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
        {#if d.hidden && !every}<button class="row fold quiet" onclick={() => (every = true)}>{d.hidden} rated lower or not rated. Show all ratings</button>{/if}
      </div>
    </section>
  {:else}
    <div class="card sec"><p class="empty">Nothing was reported in the last 7 days for what is chosen here.</p></div>
  {/each}

  <!-- The list of Have I Been Pwned is used under a license that asks for its name and a link. -->
  {#if has('pwnwatch') || has('hibp')}
    <p class="key">
      {#if has('pwnwatch')}<span>Incidents from <button class="text" onclick={() => link('https://pwn.watch')}>pwn.watch</button>, whose summaries are not advisories of a vendor.</span>{/if}
      {#if has('hibp')}<span>Leaked accounts from <button class="text" onclick={() => link('https://haveibeenpwned.com')}>Have I Been Pwned</button>, CC BY 4.0.</span>{/if}
    </p>
  {/if}
  {#if data.checked}<p class="key">Advisories updated {ago(data.checked, app.data?.now ?? Math.floor(Date.now() / 1000))}</p>{/if}
{:else if problem}<div class="card"><p class="empty">{problem}</p></div>
{:else}<div class="card"><p class="empty">Looking…</p></div>{/if}

<style>
  .filters { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 22px; }
  .sec > header small { color: var(--text-3); font-size: 12.5px; }
  .fold { justify-content: center; min-height: 40px; color: var(--text-2); font-size: 12.5px; font-weight: 500; }
  .fold.quiet { font-weight: 400; color: var(--text-3); }
  .rest { min-height: 40px; color: var(--text-3); font-size: 12.5px; }
  .card :global(.row ~ .row), .card :global(.told + .row) { border-top: 1px solid var(--line); }
  .text { color: var(--text-2); font-size: 12.5px; text-decoration: underline; text-underline-offset: 3px; }
</style>
