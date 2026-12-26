<script lang="ts">
  import Name from '../lib/Name.svelte';
  import { ask, last, type Statistics } from '../lib/api';
  import { app, go } from '../lib/state.svelte';
  import Icon from '../lib/Icon.svelte';
  import { rise } from '../lib/motion';
  import Live from '../lib/stats/Live.svelte';
  import Seg from '../lib/Seg.svelte';
  import { date, folder, home, plural, size } from '../lib/text';

  let days = $state(30);
  const earlier = last<Statistics>('statistics', { days: 30 });
  let data = $state<Statistics | null>(earlier);
  /** The period of the figures on screen. They settle in anew when it changes, not when they only count on. */
  let shown = $state(earlier ? 30 : 0);
  /** Sections that were not there when the screen opened come in with a fade. */
  const late = !earlier;
  $effect(() => {
    void app.version;
    const wanted = days;
    void ask<Statistics>('statistics', { days }).then((a) => { if (wanted === days) { data = a; shown = wanted; } }).catch(() => {});
  });
  const RANGES: [number, string, string][] = [[7, '7 days', 'in the last 7 days'], [30, '30 days', 'in the last 30 days'], [365, 'Year', 'in the last 12 months']];
  const n = (v: number) => v.toLocaleString('en-US');
  const sum = (k: 'checked' | 'first' | 'held' | 'malware') => data!.ecosystems.reduce((a, e) => a + e[k], 0);
  function of(key: string) {
    const day = data!.series.filter((s) => s.at === key), all = (kind: string) => day.filter((s) => s.kind === kind).reduce((a, s) => a + s.n, 0);
    const parts = data!.ecosystems.map((e) => ({ name: e.name, n: day.filter((s) => s.kind === 'checked' && s.ecosystem === e.id).reduce((a, s) => a + s.n, 0) })).filter((p) => p.n).sort((a, b) => b.n - a.n);
    return { n: all('checked'), bytes: day.filter((s) => s.kind === 'checked').reduce((a, s) => a + (s.bytes ?? 0), 0), waited: all('waited'), blocked: all('blocked'), parts };
  }
  let at = $state(-1);
  const said = (b: (typeof bars)[number]) => `${b.name}: ${n(b.n)} files checked${b.waited ? `, ${n(b.waited)} had to wait` : ''}${b.blocked ? `, ${n(b.blocked)} blocked` : ''}`;
  function move(e: KeyboardEvent) {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (step) { e.preventDefault(); at = Math.min(bars.length - 1, Math.max(0, (at < 0 ? bars.length : at) + step)); }
    if (e.key === 'Escape') at = -1;
  }
  /** Days without a download are missing in the answer, not in the chart. */
  const bars = $derived.by(() => {
    if (!data) return [];
    const month = data.step === 'month', count = month ? 12 : days, two = (v: number) => String(v).padStart(2, '0');
    return Array.from({ length: count }, (_, i) => {
      const at = new Date(data!.now * 1000);
      if (month) at.setMonth(at.getMonth() - (count - 1 - i), 1);
      else at.setDate(at.getDate() - (count - 1 - i));
      const key = `${at.getFullYear()}-${two(at.getMonth() + 1)}${month ? '' : `-${two(at.getDate())}`}`;
      return { name: at.toLocaleDateString([], month ? { month: 'short', year: 'numeric' } : { day: 'numeric', month: 'short' }), ...of(key) };
    });
  });
  const max = $derived(Math.max(1, ...bars.map((b) => b.n)));
</script>

<div class="head">
  <div><h1>Statistics</h1><p class="lead">What came through, and what didn’t, {RANGES.find((r) => r[0] === days)![2]}.</p></div>
  <span class="sp"></span>
  <Seg label="Period" value={days} options={RANGES} pick={(d) => { days = d; at = -1; }} />
</div>
<Live />
{#if !data}
  <div class="card skel" aria-hidden="true"></div>
  <section class="sec"><div class="card skel tall" aria-hidden="true"></div></section>
{:else}
  {@const most = Math.max(1, ...data.ecosystems.map((e) => e.checked))}
  <div class="card figs" class:late>
    {#each [[sum('checked'), 'files checked'], [sum('first'), 'versions used for the first time'], [sum('held'), 'versions had to wait'], [sum('malware'), 'malware blocked']] as [v, name]}<div>{#key shown}<b>{n(v as number)}</b>{/key}<small>{name}</small></div>{/each}
  </div>
  <section class="sec" class:late>
    <header><h3>Files checked</h3><span>{data.step === 'month' ? 'Per month' : 'Per day'}</span></header>
    <div class="card pad">
      <div class="chart" onpointerleave={() => (at = -1)} role="presentation">
        <div class="cols24" use:rise={'files'} role="slider" tabindex="0" aria-label="Files checked, by {data.step}" aria-valuemin={0} aria-valuemax={bars.length - 1} aria-valuenow={at < 0 ? bars.length - 1 : at} aria-valuetext={said(bars[at] ?? bars.at(-1)!)} onkeydown={move} onblur={() => (at = -1)}>
          {#each bars as b, i}<span class:on={i === at} onpointerenter={() => (at = i)} role="presentation"><i style="height:{b.n ? Math.max(2, (b.n / max) * 100) : 0}%"></i></span>{/each}
        </div>
        {#if bars[at]}
          {@const b = bars[at]}
          {@const x = ((at + 0.5) / bars.length) * 100}
          <div class="tip glass" style="left:{x}%;transform:translateX(-{x}%)">
            <b>{b.name}</b>
            <dl>
              <dt>Files checked</dt><dd>{n(b.n)}</dd>
              {#if b.bytes}<dt>Size</dt><dd>{size(b.bytes)}</dd>{/if}
              {#each b.parts as p}<dt class="in">{p.name}</dt><dd>{n(p.n)}</dd>{/each}
              {#if b.waited}<dt class="held">Had to wait</dt><dd>{n(b.waited)}</dd>{/if}
              {#if b.blocked}<dt class="bad">Blocked</dt><dd>{n(b.blocked)}</dd>{/if}
            </dl>
          </div>
        {/if}
      </div>
      <div class="ends"><span>{bars[0].name}</span><span>{bars.at(-1)!.name}</span></div>
    </div>
  </section>
  <section class="sec" class:late>
    <header><h3>By ecosystem</h3></header>
    <div class="card">
      <table>
        <thead><tr><th>Ecosystem</th><th>Checked</th><th class="barcol"><span class="vh">Share</span></th>{#if data.traffic?.total}<th>Size</th>{/if}<th>Had to wait</th><th>Malware</th><th>Known problems now</th></tr></thead>
        <tbody>
          {#each data.ecosystems as e (e.id)}
            <tr><th scope="row"><button class="link" onclick={() => go('packages', '', 'all', e.id)}>{e.name}</button></th><td>{n(e.checked)}</td><td class="barcol"><i style="width:{(e.checked / most) * 100}%"></i></td>{#if data.traffic?.total}<td style="white-space:nowrap">{e.bytes ? size(e.bytes) : '–'}</td>{/if}<td>{n(e.held)}</td><td>{n(e.malware)}</td><td>{n(e.problems)}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>
  {#if data.traffic?.total}
    {@const t = data.traffic}
    <section class="sec" class:late>
      <header><h3>Traffic</h3>{#if t.since}<span>Package files, sizes counted since {date(t.since)}</span>{/if}</header>
      <div class="card figs">
        <div><b>{size(t.total)}</b><small>came through</small></div>
        <div><b>{size(t.again)}</b><small>of it had come through before</small></div>
      </div>
    </section>
    {#if t.repeated.length}
      <section class="sec" class:late>
        <header><h3>Downloaded again and again</h3><span>A cache that lasts between builds would save this</span></header>
        <div class="card">
          {#each t.repeated as r (`${r.ecosystem} ${r.package} ${r.version} ${r.file}`)}
            <button class="row" onclick={() => (app.details = { ecosystem: r.ecosystem, package: r.package, version: r.version })}>
              <span class="m"><b><Name text={r.package} /> {r.version}</b><small>{r.name}, {r.file}{r.projects.length ? `, in ${folder(r.projects[0])}${r.projects.length > 1 ? ` and ${plural(r.projects.length - 1, 'other project', 'other projects')}` : ''}` : ''}</small></span>
              <span class="num tag">{n(r.n)} times, {size(r.bytes)}</span><Icon name="chev" size={14} tone="dim" />
            </button>
          {/each}
        </div>
      </section>
    {/if}
  {/if}
  {#if data.projects.length}
    <section class="sec" class:late>
      <header><h3>Busiest projects</h3></header>
      <div class="card">{#each data.projects as p}<button class="row" onclick={() => go('packages', '', 'all', 'all', p.project)}><span class="m"><b>{folder(p.project)}</b><small class="path">{home(p.project)}</small></span><span class="num tag">{n(p.n)} files{p.bytes ? `, ${size(p.bytes)}` : ''}</span><Icon name="chev" size={14} tone="dim" /></button>{/each}</div>
    </section>
  {/if}
{/if}
