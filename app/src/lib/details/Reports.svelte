<script lang="ts">
  import { tick } from 'svelte';
  import type { Details, Report } from '../api';
  import Exploited from '../Exploited.svelte';
  import Icon from '../Icon.svelte';
  import { act, link } from '../state.svelte';
  import Level from '../Level.svelte';
  import { byLevel, folder, home, level } from '../text';
  import Inline from './Inline.svelte';
  import { covering, markable } from './marks';
  import Why from './Why.svelte';

  /** `project` and `advisory` are set when the panel was opened from a problem of a project. */
  let { d, project, advisory }: { d: Details; project: string; advisory: string } = $props();
  /** Says which version fixes a report only where the summary above does not. */
  const fix = (r: Report) => {
    // A list of extensions names no fixed version.
    if (d.add_on && !r.fixed_in) return '';
    if (!d.version) return r.fixed_in ? `Fixed in ${r.fixed_in}` : 'No fix yet';
    if (r.malware || r.fixed_in === d.update_to) return '';
    return r.fixed_in ? `Fixed in ${r.fixed_in}` : d.reports.length > 1 ? 'No fix yet' : '';
  };
  const reports = $derived([...d.reports].sort(byLevel));
  /** Reports are written in Markdown, by others. It is shown as text, with the marks that only get in the way left out. */
  const plain = (text: string) => text.replace(/^\s*```.*$/gm, '').replace(/^#+\s*/gm, '').replace(/\*\*/g, '').replace(/\[([^\]\n]+)\]\([^)\n]+\)/g, '$1').replace(/\n{3,}/g, '\n\n').trim();
  /** The report that is asked about. */
  let asking = $state('');
  /** Where the focus goes once a change shows. */
  let next = $state<{ id: string; project: string; marked: boolean } | null>(null);
  let box: HTMLElement | undefined = $state();
  const row = (id: string) => box!.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"]`);

  $effect(() => {
    if (!next || !!d.not_relevant?.some((m) => m.advisory === next!.id && m.project === next!.project) !== next.marked) return;
    const at = row(next.id);
    (at?.querySelector<HTMLElement>(next.marked ? `[data-undo="${CSS.escape(next.project)}"]` : '[data-ask]') ?? at)?.focus();
    next = null;
  });

  const mark = (r: Report, where: string, reason: string | null) => act(
    reason === null ? `${d.package} is relevant again in ${folder(where)}` : `${d.package} is marked as not relevant in ${folder(where)}`,
    'not-relevant', { project: where, ecosystem: d.ecosystem, package: d.package, advisory: r.id, reason });
  async function save(r: Report, where: string, reason: string) {
    if (!(await mark(r, where, reason))) return;
    asking = '';
    next = { id: r.id, project: where, marked: true };
  }
  async function undo(r: Report, where: string) {
    next = { id: r.id, project: where, marked: false };
    if (!(await mark(r, where, null))) next = null;
  }
  async function cancel() {
    const id = asking;
    asking = '';
    await tick();
    row(id)?.querySelector<HTMLElement>('[data-ask]')?.focus();
  }
  /** Closes the question, if one is open. */
  export function dismiss() {
    if (!asking) return false;
    void cancel();
    return true;
  }
  /** Brings the report that was chosen into view, and starts the keyboard there. */
  function reveal(li: HTMLElement, chosen: boolean) {
    if (!chosen) return;
    requestAnimationFrame(() => {
      const view = li.closest<HTMLElement>('.scroll')!, at = li.getBoundingClientRect(), seen = view.getBoundingClientRect();
      if (at.top < seen.top || at.bottom > seen.bottom) view.scrollTop += at.top - seen.top - Math.max(0, (seen.height - at.height) / 3);
      if (document.activeElement === view) li.focus({ preventScroll: true });
    });
  }
</script>

<section class="sec" bind:this={box}>
  <header><h3>{d.version ? (d.reports.length === 1 ? 'The problem' : 'The problems') : 'All reports'}</h3></header>
  <ul>
    {#each reports as r (r.id)}
      {@const marks = r.malware ? [] : (d.not_relevant ?? []).filter((m) => m.advisory === r.id)}
      {@const open = markable(d, r, project)}
      {@const chosen = r.id === advisory && reports.length > 1}
      <li data-id={r.id} tabindex="-1" class:chosen class:settled={!!project && !r.malware && !!covering(d, r.id, project)} use:reveal={chosen}>
        <Level level={level(r)} />
        <div class="body">
          {#if chosen}<span class="vh">The report you opened.</span>{/if}
          <p><Inline text={r.malware ? r.summary || (d.add_on ? 'Listed as malware' : 'Malicious package') : r.summary || 'The report has no short description.'} /></p>
          {#if r.text}<details open={chosen || reports.length === 1}><summary>What the report says</summary><p class="said">{plain(r.text)}</p></details>{/if}
          <div class="foot"><div class="meta">
            <button class="id" title="Read the report" onclick={() => link(r.url)}><span class="vh">Read the report </span>{r.id}<Icon name="open" size={12} /></button>
            {#if r.cves.length}<span title={r.cves.join(', ')}>{r.cves[0]}{r.cves.length > 1 ? ` and ${r.cves.length - 1} more` : ''}</span>{/if}
            {#if fix(r)}<span class="fix">{fix(r)}</span>{/if}
            {#if r.exploited}<Exploited />{/if}
          </div>
            {#if open.length}<button class="quiet ask" data-ask aria-expanded={asking === r.id} onclick={() => (asking = asking === r.id ? '' : r.id)}>Not relevant…<span class="vh"> {r.id}</span></button>{/if}
          </div>
          {#each marks as m (m.project)}
            <div class="off" title={home(m.project)}>
              <p>Not relevant in {folder(m.project)}<small>{m.reason}</small></p>
              <button class="quiet" data-undo={m.project} onclick={() => undo(r, m.project)}>Undo<span class="vh">: {r.id} is relevant again in {folder(m.project)}</span></button>
            </div>
          {/each}
        </div>
        {#if asking === r.id && open.length}<div class="form"><Why name={d.package} projects={open} save={(where, reason) => save(r, where, reason)} {cancel} /></div>{/if}
      </li>
    {/each}
  </ul>
</section>

<style>
  ul { list-style: none; margin: -6px -10px -8px; }
  li { position: relative; display: grid; grid-template-columns: 82px minmax(0, 1fr); gap: 0 10px; padding: 10px; border-radius: var(--r-m); }
  li + li::before { content: ""; position: absolute; top: 0; left: 10px; right: 10px; height: 1px; background: color-mix(in srgb, var(--text) 10%, transparent); }
  /* The one that was clicked to get here. */
  li.chosen { background: color-mix(in srgb, var(--text) 7%, transparent); }
  li.chosen::before, li.chosen + li::before { content: none; }
  li:focus { outline: 0; }
  li > :global(.st) { justify-self: start; align-self: start; height: 21px; padding: 0 8px; }
  li > :global(.st.unrated) { background: color-mix(in srgb, var(--text) 8%, transparent); }
  li.settled > :global(.st) { opacity: .7; }
  li.settled .body > p { color: var(--text-2); }
  .form { grid-column: 1 / -1; margin-top: 10px; }
  summary { margin-top: 4px; width: max-content; color: var(--text-2); font-size: 12px; font-weight: 500; }
  .said { margin-top: 4px; white-space: pre-wrap; font-size: 13px; color: var(--text-2); }
  p { overflow-wrap: anywhere; text-wrap: pretty; line-height: 1.45; }
  /* The action keeps its corner, and what is said about the report wraps beside it. */
  .foot { display: flex; align-items: flex-end; gap: 8px; margin-top: 4px; }
  .meta { flex: 1; min-width: 0; display: flex; flex-wrap: wrap; align-items: center; gap: 2px 12px; color: var(--text-2); font-size: 12px; }
  .id { display: inline-flex; align-items: center; gap: 4px; min-height: 20px; border-radius: 4px; color: var(--text-2); overflow-wrap: anywhere; text-decoration: underline; text-decoration-color: color-mix(in srgb, var(--text) 25%, transparent); text-underline-offset: 3px; }
  .id:hover { color: var(--text); text-decoration-color: currentColor; }
  .fix { color: var(--text); font-weight: 500; }
  .quiet { flex: none; min-height: 24px; padding: 0 8px; border-radius: 6px; color: var(--text-2); font-size: 12px; font-weight: 500; white-space: nowrap; }
  .quiet:hover, .quiet[aria-expanded="true"] { background: color-mix(in srgb, var(--text) 9%, transparent); color: var(--text); }
  .ask { margin: 0 -8px -2px 0; }
  .off { display: flex; align-items: flex-start; gap: 8px; margin-top: 8px; padding: 6px 10px 7px; border: 1px solid var(--line-2); border-radius: 9px; font-size: 12px; }
  .off p { flex: 1; min-width: 0; font-weight: 500; }
  .off small { display: block; color: var(--text-2); font-size: 12px; font-weight: 400; }
  .off .quiet { margin-right: -5px; color: var(--text); }
</style>
