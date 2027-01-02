<script lang="ts">
  import Name from '../Name.svelte';
  import Exploited from '../Exploited.svelte';
  import type { Marked, Problem, Project } from '../api';
  import Icon from '../Icon.svelte';
  import SendToClaude from '../SendToClaude.svelte';
  import Level from '../Level.svelte';
  import { unfold } from '../motion';
  import { act, app, copy } from '../state.svelte';
  import { byLevel, folder, level, split } from '../text';

  // Made new for every project, so nothing that is open here carries over to the next one.
  let { project, marking }: { project: Project; marking: () => void } = $props();
  const key = (p: Problem) => `${p.ecosystem} ${p.package} ${p.version} ${p.advisory}`;
  const problems = $derived([...project.problems].sort((a, b) => byLevel(a, b) || a.package.localeCompare(b.package)));
  const marked = $derived([...(project.not_relevant ?? [])].sort(byLevel));
  let unfolded = $state(false);
  let box: HTMLElement | undefined = $state();
  /** The row something is done with, to find a place for the focus if it leaves its list. */
  type Spot = { id: string; list: 'problems' | 'marked'; at: number };
  let opened: Spot | null = null, restored: Spot | null = null;
  const place = ({ id, list }: Spot) => ({ problems, marked })[list].findIndex((p) => key(p) === id);
  /** Focuses the row, or the one that took its place. */
  function land(spot: Spot) {
    const rows = box!.querySelectorAll<HTMLElement>(`[data-${spot.list}]`), at = place(spot);
    (rows[at < 0 ? Math.min(spot.at, rows.length - 1) : at] ?? box!.querySelector<HTMLElement>('.fold, button'))?.focus();
  }

  $effect(() => {
    if (!restored || place(restored) >= 0) return;
    land(restored);
    restored = null;
  });
  // Back from the panel. What was done there may have taken the row out of its list, or made it anew.
  $effect(() => {
    if (app.details || !opened) return;
    land(opened);
    opened = null;
  });

  function open(p: Problem, list: Spot['list'], at: number) {
    // Holds the project in place, so marking in the panel does not sort or filter it away.
    marking();
    opened = { id: key(p), list, at };
    app.details = { ecosystem: p.ecosystem, package: p.package, version: p.version, project: project.path, advisory: p.advisory };
  }
  async function restore(p: Marked, at: number) {
    marking();
    restored = { id: key(p), list: 'marked', at };
    if (!(await act(`${p.package} is relevant again in ${folder(p.from)}`, 'not-relevant', { project: p.from, ecosystem: p.ecosystem, package: p.package, advisory: p.advisory, reason: null }))) restored = null;
  }
  const found = () => problems.map((v) => `- ${v.package} ${v.version} (${v.ecosystem}, ${v.advisory}, ${v.severity})`).join('\n');
  const prompt = () => project.add_on ? `Look into the ${project.add_on}s of ${project.path} that Guardian Shield reports:\n${found()}\nCheck with \`guardian extensions\` and \`guardian explain\` what is known about each, and tell me how to remove or replace it. Do not uninstall, delete or change anything before I agree.` : `Fix the known problems in the packages of ${project.path}. Guardian Shield found:\n${problems.map((v) => `- ${v.package} ${v.version} (${v.ecosystem}, ${v.advisory}, ${v.severity}): ${v.fixed_in ? `fixed in ${v.fixed_in}` : 'no fixed version yet'}`).join('\n')}\nUpdate to a fixed version, run the tests, and check again with the list_vulnerabilities tool of Guardian Shield. If a version is refused because it is too new, use the oldest one that has the fix.`;
</script>

<div bind:this={box}>
  {#if problems.length}
    <section class="sec">
      <header class="wraps"><h3>Known problems</h3><span>{split(problems)}</span></header>
      <ul class="card">
        {#each problems as v, i (key(v))}
          <li><button class="row" data-problems onclick={() => open(v, 'problems', i)}><span class="m"><b><Name text={v.package} short /></b><small>{v.version} · {v.fixed_in ? `Update to ${v.fixed_in}` : !project.add_on ? 'No fixed version yet' : v.malware ? 'Remove it' : 'A warning'}, {v.advisory}</small></span>{#if v.exploited}<Exploited />{/if}<Level level={level(v)} /></button></li>
        {/each}
      </ul>
    </section>
  {:else}<p class="clean">Nothing to fix.</p>{/if}
  {#if marked.length}
    <div class="marked">
      <button class="btn sm ghost fold" aria-expanded={unfolded} onclick={() => (unfolded = !unfolded)}><span class:turned={unfolded}><Icon name="chev" size={13} /></span>{marked.length} not relevant</button>
      {#if unfolded}
        <ul class="card" transition:unfold>
          {#each marked as v, i (key(v))}
            <li class="gone">
              <button class="row" onclick={() => open(v, 'marked', i)}><span class="m"><b><Name text={v.package} short /></b><small class="reason">{v.version} · {v.reason}</small>{#if v.from !== project.path}<small>Set in {folder(v.from)}</small>{/if}<small>{v.advisory}</small></span><Level level={level(v)} /></button>
              <button class="btn sm again" data-marked aria-label="Relevant again: {v.package} {v.version}{v.from !== project.path ? `, in ${folder(v.from)}` : ''}" onclick={() => restore(v, i)}>Relevant again</button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
  {#if problems.length}<div class="acts"><button class="btn primary" onclick={() => copy(prompt(), 'Prompt')}><Icon name="copy" size={15} />Copy prompt for an agent</button><SendToClaude prompt={() => prompt()} folder={project.path.startsWith('/') ? project.path : undefined} /></div>{/if}
</div>

<style>
  ul { list-style: none; }
  li + li { border-top: 1px solid var(--line); }
  .wraps { flex-wrap: wrap; row-gap: 0; }
  .clean { margin-bottom: 10px; }
  .marked { margin: -18px 0 20px; }
  .clean + .marked { margin-top: 0; }
  .fold { margin-left: -11px; }
  .fold span { display: flex; }
  .turned { transform: rotate(90deg); }
  .marked .card { margin-top: 6px; }
  .reason { overflow-wrap: anywhere; }
  .marked .row .m small.reason { color: var(--text-2); }
  /* Under the text, so the tags of both lists share one edge. */
  .gone .row { min-height: 0; padding-bottom: 2px; }
  .again { margin: 4px 0 12px 16px; }
</style>
