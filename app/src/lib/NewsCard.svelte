<script lang="ts">
  import { ask, last, type Feed, type FeedRow } from './api';
  import { dayName } from './days';
  import Level from './Level.svelte';
  import { app, go } from './state.svelte';
  import { level, plural } from './text';

  // The same question as News begins with, so each of them has the other's answer to show at once.
  const question = { all: false, every: false };
  let data = $state<Feed | null>(last<Feed>('feed', question));
  // An older service cannot tell, and then there is no card.
  $effect(() => { void ask<Feed>('feed', question).then((a) => (data = a)).catch(() => {}); });

  const worst = (r: FeedRow) => (r.exploited ? 0 : r.severity === 'Critical' ? 1 : 2);
  const top = $derived((data?.days ?? []).flatMap((d) => d.rows.map((r) => ({ ...r, day: d.day }))).sort((a, b) => worst(a) - worst(b)).slice(0, 3));
  const malware = $derived((data?.days ?? []).flatMap((d) => d.malware).reduce((a, m) => a + m.n, 0));
  const others = $derived((data?.days ?? []).reduce((a, d) => a + d.exploited.length, 0));
  const listed = $derived(data?.listed?.length ?? 0);
</script>

{#if data && (top.length || malware || others || listed)}
  <section class="sec">
    <header><h3>New this week</h3><span>{data.all ? 'All ecosystems' : 'My ecosystems'}</span></header>
    <div class="card">
      {#each top as r (`${r.ecosystem} ${r.package} ${r.day}`)}
        <button class="row" onclick={() => (app.details = { ecosystem: r.ecosystem, package: r.package, version: '', advisory: r.advisory })}>
          <span class="m"><b>{r.package}</b><small>{r.name} · {dayName(r.day, data.today, data.yesterday)}</small></span>
          <Level level={level({ ...r, malware: false })} />
        </button>
      {/each}
      <button class="row" onclick={() => go('news')}>
        <span class="m"><b class="all">See everything new</b><small>{[listed && `${listed} on your list`, malware && plural(malware, 'malicious package'), others && `${others} exploited in other software`].filter(Boolean).join(', ')}</small></span>
      </button>
    </div>
  </section>
{/if}

<style>
  .all { color: var(--accent); }
</style>
