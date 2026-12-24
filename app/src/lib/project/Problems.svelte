<script lang="ts">
  import { tick } from 'svelte';
  import type { Marked, Problem, Project } from '../api';
  import Icon from '../Icon.svelte';
  import Level from '../Level.svelte';
  import { act, app, copy } from '../state.svelte';
  import { byLevel, folder, level, relation, split } from '../text';
  import Why from './Why.svelte';

  // Made new for every project, so nothing that is open here carries over to the next one.
  let { project, marking }: { project: Project; marking: () => void } = $props();
  const key = (p: Problem) => `${p.ecosystem} ${p.package} ${p.version} ${p.advisory}`;
  const problems = $derived([...project.problems].sort((a, b) => byLevel(a, b) || a.package.localeCompare(b.package)));
  const marked = $derived([...(project.not_relevant ?? [])].sort(byLevel));
  /** The row that is asked about. */
  let asking = $state('');
  let unfolded = $state(false);
  let box: HTMLElement | undefined = $state();
  /** Where the focus goes once the row that had it has left. */
  let next: { gone: string; list: 'problems' | 'marked'; at: number } | null = null;

  $effect(() => {
    const lists = { problems, marked };
    if (!next || lists[next.list].some((p) => key(p) === next!.gone)) return;
    const { list, at } = next;
    next = null;
    const rows = box!.querySelectorAll<HTMLElement>(`[data-${list}]`);
    (rows[Math.min(at, rows.length - 1)] ?? box!.querySelector<HTMLElement>('.fold'))?.focus();
  });

  const open = (p: Problem) => (app.details = { ecosystem: p.ecosystem, package: p.package, version: p.version });
  const mark = (p: Problem, from: string, reason: string | null) => act(
    reason === null ? `${p.package} is relevant again in ${folder(from)}` : `${p.package} is marked as not relevant in ${folder(from)}`,
    'not-relevant', { project: from, ecosystem: p.ecosystem, package: p.package, advisory: p.advisory, reason });
  async function hide(p: Problem, at: number, reason: string) {
    marking();
    next = { gone: key(p), list: 'problems', at };
    if (await mark(p, project.path, reason)) asking = '';
    else next = null;
  }
  async function restore(p: Marked, at: number) {
    marking();
    next = { gone: key(p), list: 'marked', at };
    if (!(await mark(p, p.from, null))) next = null;
  }
  async function cancel(at: number) {
    asking = '';
    await tick();
    box?.querySelectorAll<HTMLElement>('.mute')[at]?.focus();
  }
  const scope = (p: Problem) => `This holds for every version of ${p.package} ${relation(project.path) ? 'in this folder' : 'in this project, its worktrees and scratch folders'}.`;
  const prompt = () => `Fix the known problems in the packages of ${project.path}. Guardian Shield found:\n${problems.map((v) => `- ${v.package} ${v.version} (${v.ecosystem}, ${v.advisory}, ${v.severity}): ${v.fixed_in ? `fixed in ${v.fixed_in}` : 'no fixed version yet'}`).join('\n')}\nUpdate to a fixed version, run the tests, and check again with the list_vulnerabilities tool of Guardian Shield. If a version is refused because it is too new, use the oldest one that has the fix.`;
</script>

<div bind:this={box}>
  {#if problems.length}
    <section class="sec">
      <header class="wraps"><h3>Known problems</h3><span>{split(problems)}</span></header>
      <ul class="card">
        {#each problems as v, i (key(v))}
          <li class:open={asking === key(v)}>
            <div class="line">
              <button class="row" data-problems onclick={() => open(v)}><span class="m"><b>{v.package} <span class="tag">{v.version}</span></b><small>{v.fixed_in ? `Update to ${v.fixed_in}` : 'No fixed version yet'}, {v.advisory}</small></span><Level level={level(v)} /></button>
              <!-- Malware is always relevant. Its row keeps the space, so the tags stay in line. -->
              {#if v.malware}<span class="none"></span>
              {:else}<button class="icon mute" title="Not relevant here…" aria-label="Mark {v.package} {v.version}, {v.advisory}, as not relevant" aria-expanded={asking === key(v)} onclick={() => (asking = asking === key(v) ? '' : key(v))}><Icon name="mute" size={15} /></button>{/if}
            </div>
            {#if asking === key(v)}<Why name={v.package} scope={scope(v)} save={(reason) => hide(v, i, reason)} cancel={() => cancel(problems.slice(0, i).filter((p) => !p.malware).length)} />{/if}
          </li>
        {/each}
      </ul>
    </section>
  {:else}<p class="clean">Nothing to fix.</p>{/if}
  {#if marked.length}
    <div class="marked">
      <button class="btn sm ghost fold" aria-expanded={unfolded} onclick={() => (unfolded = !unfolded)}><span class:turned={unfolded}><Icon name="chev" size={13} /></span>{marked.length} not relevant</button>
      {#if unfolded}
        <ul class="card">
          {#each marked as v, i (key(v))}
            <li>
              <div class="line">
                <button class="row" onclick={() => open(v)}><span class="m"><b>{v.package} <span class="tag">{v.version}</span></b><small class="reason">{v.reason}</small>{#if v.from !== project.path}<small>Set in {folder(v.from)}</small>{/if}<small>{v.advisory}</small></span><Level level={level(v)} /></button>
                <button class="btn sm again" data-marked aria-label="Relevant again: {v.package} {v.version}{v.from !== project.path ? `, in ${folder(v.from)}` : ''}" onclick={() => restore(v, i)}>Relevant again</button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
  {#if problems.length}<button class="btn primary" onclick={() => copy(prompt(), 'Prompt')}><Icon name="copy" size={15} />Copy prompt for an agent</button>{/if}
</div>

<style>
  ul { list-style: none; }
  li + li { border-top: 1px solid var(--line); }
  .wraps { flex-wrap: wrap; row-gap: 0; }
  .line { display: flex; align-items: center; }
  .line:hover, li.open > .line { background: var(--hover); }
  .row { flex: 1; min-width: 0; }
  button.row:hover { background: none; }
  .mute, .none { flex: none; width: 30px; margin-right: 8px; }
  /* Quiet until the row is pointed at or has the focus. Still there for screen readers, and always there without a pointer. */
  .mute { opacity: 0; }
  .line:hover .mute, .line:focus-within .mute, li.open .mute { opacity: 1; }
  @media (hover: none) { .mute { opacity: 1; } }
  .clean { margin-bottom: 10px; }
  .marked { margin: -18px 0 20px; }
  .clean + .marked { margin-top: 0; }
  .fold { margin-left: -11px; }
  .fold span { display: flex; }
  .turned { transform: rotate(90deg); }
  .marked .card { margin-top: 6px; }
  .reason { overflow-wrap: anywhere; }
  .marked .row .m small.reason { color: var(--text-2); }
  .again { flex: none; margin-right: 12px; }
</style>
