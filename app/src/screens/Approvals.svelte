<script lang="ts">
  import Name from '../lib/Name.svelte';
  import { ask, type Blocked, type Details } from '../lib/api';
  import Age from '../lib/Age.svelte';
  import Countdown from '../lib/Countdown.svelte';
  import Find from '../lib/Find.svelte';
  import NoMatch from '../lib/NoMatch.svelte';
  import Pick from '../lib/Pick.svelte';
  import Seg from '../lib/Seg.svelte';
  import Icon from '../lib/Icon.svelte';
  import SendToClaude from '../lib/SendToClaude.svelte';
  import { allow, allowAll, allowUnsigned, app, clearWaiting, copy, deny, fail, go, held, link, pause, trust, wait, type Held } from '../lib/state.svelte';
  import { ago, chain, choices, fits, folder, home, moment, names, pluginId, quiet, span, tail } from '../lib/text';

  const d = $derived(app.data!);
  const all = $derived(held(d.waiting));
  const refused = $derived(d.blocked.filter((b) => b.at > (d.cleared ?? 0)));
  // Kept to this screen: a filter from elsewhere must not hide something that waits for an answer.
  let search = $state(''), project = $state('all'), ecosystem = $state('all'), kind = $state('all');
  function reset() { search = ''; project = ecosystem = kind = 'all'; }
  const shown = (e: string, projects: string[], ...texts: (string | null | undefined)[]) =>
    (ecosystem === 'all' || e === ecosystem) && (project === 'all' || projects.includes(project)) && fits(search, ...texts, ...projects.map(folder));
  const of = (k: string) => kind === 'all' || kind === k;
  const fitting = (w: Held) => shown(w.ecosystem, w.projects, w.package, w.version, w.tool, lane(w.ecosystem));
  const asked = $derived(of('asked') ? all.filter((w) => w.asked && fitting(w)) : []);
  const newer = $derived(of('newer') ? all.filter((w) => !w.asked && fitting(w)) : []);
  const blocked = $derived(of('blocked') ? refused.filter((b) => shown(b.ecosystem, b.project ? [b.project] : [], b.package, b.version, b.tool, b.advisory, lane(b.ecosystem))) : []);
  const total = $derived(all.length + refused.length);
  const projects = $derived(choices([...all.flatMap((w) => w.projects), ...refused.map((b) => b.project)], folder));
  const ecosystems = $derived(choices([...all.map((w) => w.ecosystem), ...refused.map((b) => b.ecosystem)], (id) => lane(id)));
  const key = (b: Blocked) => `${b.ecosystem} ${b.package} ${b.version} ${b.project}`;
  const current = $derived([...asked, ...newer].find((w) => w.id === app.chosen) ?? blocked.find((b) => key(b) === app.chosen) ?? asked[0] ?? blocked[0] ?? newer[0]);
  const chosen = $derived(current && ('reason' in current ? key(current as Blocked) : (current as Held).id));
  const lane = (id: string) => d.lanes.find((l) => l.id === id)?.name ?? id;
  const page = (ecosystem: string, name: string, version: string) => ask<Details>('details', { ecosystem, package: name, version }).then((a) => link(a.page)).catch((e) => fail(e));
  const WHY: Record<string, string> = {
    malware: 'This is known malware. It was stopped before it reached your Mac, and it can’t be approved.',
    'bad-signature': 'This file does not match what its registry signed or listed. It was stopped, and it can’t be approved.',
    insecure: 'It was asked for over http, without encryption. Anyone between you and the server could have changed it. Use the https address of the repository, or see Repositories in Settings.',
    denied: 'You never want this package, so it was stopped. It is on your list in Settings, under Never allow.',
    vulnerable: 'This version has a serious known problem, and your settings block those. You can still allow it, if you know that the problem doesn’t affect you.',
  };
  const how = (b: Blocked) => (b.reason === 'insecure' ? 'Change the address of the repository to https, or use another repository.' : 'Find out what requires it, remove or replace it, and update the lockfile.');
  const prompt = (b: Blocked) => `Guardian Shield blocked ${b.package} ${b.version} (${b.ecosystem}), reason: ${b.reason}${b.advisory ? ` (${b.advisory})` : ''}. ${b.project ? `The project is ${b.project}. ` : ''}${how(b)} Do not try to get around the block.`;
</script>

{#snippet row(w: Held)}
  <button class="row" role="option" aria-selected={w === current} onclick={() => (app.chosen = w.id)}>
    <span class="m"><b><Name text={w.package} short /></b><small>{quiet(w.version, names(w.projects))}</small></span>
    {#if w.held_until}<Countdown until={w.held_until} />{/if}
    <span class="st held">{w.allowed_at ? span(w.allowed_at - d.now) : w.why === 'other-signer' ? 'New key' : w.why ? 'Not signed' : 'No date'}</span>
  </button>
{/snippet}
{#snippet title(ecosystem: string, name: string, version: string)}
  {@const plugin = pluginId(name)}
  <div class="title"><div><p class="tag">{lane(ecosystem)}{#if plugin}<span class="pill">plugin</span>{/if}</p><h2>{#if plugin}<Name text={plugin} dim={false} />{:else}<Name text={name} />{/if} <span class="tag">{version}</span></h2>{#if plugin}<p class="coord"><code class="chipcode" title="The whole name">{name}</code><button class="btn sm" onclick={() => copy(name, 'Name')}><Icon name="copy" size={14} />Copy</button></p>{/if}</div><button class="icon" title="Package page" aria-label="Open the package page" onclick={() => page(ecosystem, name, version)}><Icon name="open" size={16} /></button></div>
{/snippet}
{#snippet proj(path: string)}
  <span class="proj" title={home(path)}>{folder(path)}<button class="icon" title="Open project" aria-label="Open project {folder(path)}" onclick={() => go('projects', path)}><Icon name="projects" size={14} /></button></span>
{/snippet}
{#snippet origin(tool: string, at: number)}
  {#if chain(tool).length}<div class="fact"><dt>Started by</dt><dd><span class="chain" title={tool}>{#each chain(tool) as c, i}{#if i}<Icon name="chev" size={12} />{/if}<span>{c}</span>{/each}</span></dd></div>{/if}
  <div class="fact"><dt>When</dt><dd>{moment(at, d.now)}</dd></div>
{/snippet}

<div class="head"><div><h1>Approvals</h1><p class="lead">{d.status.wait_days ? `New versions wait ${d.status.wait_days === 1 ? '1 day' : `${d.status.wait_days} days`}. You decide what can’t.` : 'New versions don’t wait, because you turned that off. Malware is still blocked.'}</p></div>
  <span class="sp"></span>
  {#if total}<button class="btn sm ghost" title="Empties this list without allowing anything" onclick={clearWaiting}>Clear all</button>{/if}
  {#if d.status.wait_days}{#if d.status.paused_until}<button class="btn sm" onclick={pause}>Wait again</button>{:else}<button class="btn sm danger" onclick={allowAll}><Icon name="bolt" size={14} />Allow everything…</button>{/if}{/if}
</div>
{#if total > 1}
  <div class="bar">
    <Find label="Find a package" bind:value={search} />
    <Pick label="Project" all="All projects" value={project} options={projects} pick={(id) => (project = id)} />
    <Pick label="Ecosystem" all="All ecosystems" value={ecosystem} options={ecosystems} pick={(id) => (ecosystem = id)} />
    <span class="sp"></span>
    <Seg label="State" value={kind} options={[['all', 'All'], ['asked', 'Asked for'], ['blocked', 'Blocked'], ['newer', 'Newer']]} pick={(id) => (kind = id)} />
  </div>
{/if}
{#if total && !current}
  <NoMatch what="entries" clear={reset} />
{:else if !current}
  <div class="card"><p class="empty">{d.cleared ? 'Nothing waits. What you cleared comes back when it’s asked for again.' : 'Nothing waits, and nothing was blocked in the last 30 days.'}</p></div>
{:else}
  <div class="split">
    <div class="card list" role="listbox" aria-label="Held packages">
      {#each asked as w (w.id)}{@render row(w)}{/each}
      {#each blocked as b (key(b))}
        <button class="row" role="option" aria-selected={b === current} onclick={() => (app.chosen = key(b))}>
          <span class="m"><b><Name text={b.package} short /></b><small>{quiet(b.version, folder(b.project) || 'No project known')}</small></span>
          <span class="st bad">{b.reason === 'malware' ? 'Malware' : 'Blocked'}</span>
        </button>
      {/each}
      {#if newer.length}
        <p class="group">Newer versions, not asked for. Your tools use an older one until then.</p>
        {#each newer as w (w.id)}{@render row(w)}{/each}
      {/if}
    </div>
    <!-- Stays in sight while the list scrolls, and starts at its top for each entry. -->
    {#key chosen}<div class="detail"><div class="card pad case">
      {#if 'reason' in current}
        {@const b = current as Blocked}
        {@render title(b.ecosystem, b.package, b.version)}
        <div class="callout bad"><Icon name="stop" /><span>{WHY[b.reason]}</span></div>
        <dl class="strip">
          {#if b.project}<div class="fact"><dt>Asked for by</dt><dd>{@render proj(b.project)}</dd></div>{/if}
          {@render origin(b.tool, b.at)}
          {#if b.advisory && b.advisory !== 'checksum'}<div class="fact"><dt>Reported in</dt><dd><button class="link" onclick={() => link(b.url ?? `https://osv.dev/vulnerability/${encodeURIComponent(b.advisory)}`)}>{b.advisory}<Icon name="open" size={13} /></button></dd></div>{/if}
        </dl>
        {#if b.project}<p class="where">{home(b.project)}</p>{/if}
        <h3 style="margin-bottom:6px">What to do</h3>
        <p style="color:var(--text-2);max-width:60ch">Find out which of your dependencies asks for it, remove that, then run the install again.</p>
        <div class="acts" style="margin-top:16px">
          {#if b.reason === 'denied'}<button class="btn" onclick={() => go('settings')}>Open Settings</button>{/if}
          <button class="btn primary" onclick={() => copy(prompt(b), 'Prompt')}><Icon name="copy" size={15} />Copy prompt for an agent</button>
          <SendToClaude prompt={() => prompt(b)} folder={b.project ?? undefined} />
          {#if b.reason === 'vulnerable'}<button class="btn" onclick={() => allow(b, false, true)}>Allow once</button><button class="btn" onclick={() => allow(b)}>Allow this version</button>{/if}
        </div>
        {#if b.reason === 'vulnerable'}<p class="key">Allow once lets one install through and leaves no rule behind. You confirm either one first.</p>{/if}
      {:else}
        {@const w = current as Held}
        {@render title(w.ecosystem, w.package, w.version)}
        <p class="lead">
          {#if w.published && w.allowed_at}Came out {ago(w.published, d.now)}. It’s allowed in {span(w.allowed_at - d.now)}.
          {:else if w.why === 'other-signer'}This version is signed with another key than the ones before. That can be a new person in the team, or someone who took over the project. Look for news from the project before you allow it.
          {:else if w.why}This version has no signature that counts: none at all, or only an old-fashioned one. Your settings allow only signed packages of this kind. It can still be fine: look at who publishes it before you allow it.
          {:else}It has no known publish date, so it waits until you decide.{/if}
        </p>
        {#if w.held_until}<p style="margin-top:10px"><Countdown until={w.held_until} /></p>{/if}
        {#if w.published && !w.why}<div style="margin-top:14px"><Age published={w.published} /></div>{/if}
        {#if w.fixes.length}<div class="callout ok"><Icon name="shieldok" /><span>It fixes a known problem in {w.used}, which you use now ({w.fixes.join(', ')}).</span></div>{/if}
        {#if w.note}<div class="callout"><Icon name="agents" /><span>An agent wrote: “{w.note}”</span></div>{/if}
        <dl class="strip">
          <div class="fact"><dt>{w.asked ? 'Asked for by' : 'Could be used by'}</dt><dd>{#each w.projects as p}{@render proj(p)}{:else}No project known{/each}</dd></div>
          {@render origin(w.tool, w.at)}
          {#if w.used}<div class="fact"><dt>Used until now</dt><dd>{w.used}</dd></div>{/if}
        </dl>
        {#if w.projects.length === 1}<p class="where">{home(w.projects[0])}</p>{/if}
        <div class="acts">
          <button class="btn primary" onclick={() => allow(w)}>Allow this version</button>
          <button class="btn" title="Lets one install through and leaves no rule behind" onclick={() => allow(w, false, true)}>Allow once</button>
          {#if w.asked && !w.quiet}<button class="btn" onclick={() => wait(w)}>Keep waiting</button>{/if}
        </div>
        <p class="key">You confirm it first. Known malware stays blocked in every case.</p>
        {#if w.why === 'unsigned'}<div class="more"><span class="m"><b>Allow this {w.publisher === w.package ? 'package' : 'publisher'} without a signature</b><small><code class="chipcode" title={w.publisher}>{tail(w.publisher)}</code> Its new versions still wait</small></span><button class="btn sm danger" onclick={() => allowUnsigned(w.ecosystem, w.publisher)}>Allow…</button></div>{/if}
        <div class="more"><span class="m"><b>Always trust this {w.publisher === w.package ? 'package' : 'publisher'}</b><small>New versions of <code class="chipcode" title={w.publisher}>{tail(w.publisher)}</code> never wait again{w.why ? ', signed or not' : ''}</small></span><button class="btn sm danger" onclick={() => trust(w.ecosystem, w.publisher, [w.publisher])}>Trust…</button></div>
        <div class="more"><span class="m"><b>Never allow this package</b><small>No version of <code class="chipcode" title={w.package}>{tail(w.package)}</code>, until you remove it in Settings</small></span><button class="btn sm" onclick={() => deny(w.ecosystem, w.package)}>Block</button></div>
      {/if}
    </div></div>{/key}
  </div>
{/if}
