<script lang="ts">
  import Name from '../lib/Name.svelte';
  import { ask, explain, type Exploit, type Found } from '../lib/api';
  import Exploited from '../lib/Exploited.svelte';
  import Icon from '../lib/Icon.svelte';
  import Level from '../lib/Level.svelte';
  import Pick from '../lib/Pick.svelte';
  import { app, link } from '../lib/state.svelte';
  import { level } from '../lib/text';

  let search = $state('');
  let problem = $state('');
  // An older service does not send the list of exploited problems.
  type Answer = { found: Found[]; more: boolean; exploited?: Exploit[] };
  let data = $state<Answer | null>(null);
  $effect(() => {
    const question = { search, ecosystem: app.ecosystem === 'all' ? null : app.ecosystem };
    if (search.trim().length < 2) { data = null; return; }
    let current = true;
    const timer = setTimeout(async () => {
      const answer = await ask<Answer>('advisories', question).catch((e) => { problem = explain(e); return null; });
      if (current && answer) { data = answer; problem = ''; }
    }, 200);
    return () => { current = false; clearTimeout(timer); };
  });
  const focus = (e: HTMLInputElement) => e.focus();
</script>

<div class="head"><div><h1>Advisories</h1><p class="lead">Look up a package before you use it. The search runs on this Mac, so nobody learns what you look for.</p></div></div>
<div class="bar">
  <label class="search wide"><Icon name="search" size={15} /><input type="search" placeholder="Package, CVE number or words" aria-label="Search advisories" bind:value={search} use:focus /></label>
  <Pick label="Ecosystem" all="All ecosystems" value={app.ecosystem} options={(app.data?.lanes ?? []).map((l) => ({ id: l.id, name: l.name }))} pick={(id) => (app.ecosystem = id)} />
</div>
{#if data}
  <div class="card">
    {#each data.found as a (`${a.ecosystem} ${a.package} ${a.id}`)}
      <button class="row" onclick={() => (app.details = { ecosystem: a.ecosystem, package: a.package, version: a.affected[0] ?? '' })}>
        <span class="eco">{a.name}</span>
        <span class="m"><b><Name text={a.package} /></b><small>{a.malware ? 'Malicious package' : a.summary || 'No short description'}</small><small>{[a.id, ...(a.also ?? []), ...a.cves].join(', ')}</small></span>
        {#if a.affected.length}<span class="st bad">You use {a.affected[0]}</span>{:else if a.used}<span class="st ok">Your version is fine</span>{/if}
        {#if a.exploited}<Exploited />{/if}<Level level={level(a)} />
      </button>
    {:else}<p class="empty">No report about a package matches. That means nothing is known, not that a package is safe.</p>{/each}
  </div>
  {#if data.more}<p class="key">Showing the 100 closest. Type more to narrow it down.</p>{/if}
  {#if data.exploited?.length}
    <section class="sec listed">
      <header><h3>Exploited right now</h3><span>From CISA’s list. Much of it is software that is no package.</span></header>
      <div class="card">
        {#each data.exploited as e (e.cve)}
          <button class="row" title="Read the report" onclick={() => link(e.url)}>
            <span class="m"><b>{e.vendor} {e.product}</b><small>{e.name}</small><small>{e.cve}, listed {e.added}</small></span>
            <Icon name="open" size={14} tone="dim" />
          </button>
        {/each}
      </div>
    </section>
  {/if}
{:else if problem}<div class="card"><p class="empty">{problem}</p></div>
{:else}<div class="card"><p class="empty">{(app.data?.status.advisories ?? 0).toLocaleString('en-US')} reports from OSV and Homebrew are stored on this Mac, with CISA’s list of exploited problems.</p></div>{/if}

<style>
  .listed { margin-top: 24px; }
  .listed header { flex-wrap: wrap; }
</style>
