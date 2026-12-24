<script lang="ts">
  import type { Details, Report } from '../api';
  import Icon from '../Icon.svelte';
  import { link } from '../state.svelte';
  import { tone } from '../text';
  import Inline from './Inline.svelte';
  import { rated, sorted } from './Verdict.svelte';

  let { d }: { d: Details } = $props();
  /** Says which version fixes a report only where the summary above does not. */
  const fix = (r: Report) => {
    if (!d.version) return r.fixed_in ? `Fixed in ${r.fixed_in}` : 'No fix yet';
    if (r.malware || r.fixed_in === d.update_to) return '';
    return r.fixed_in ? `Fixed in ${r.fixed_in}` : d.reports.length > 1 ? 'No fix yet' : '';
  };
</script>

<section class="sec">
  <header><h3>{d.version ? (d.reports.length === 1 ? 'The problem' : 'The problems') : 'All reports'}</h3></header>
  <ul>
    {#each sorted(d.reports) as r (r.id)}
      <li>
        <span class="st {tone(r)}">{rated(r)}</span>
        <div>
          <p><Inline text={r.malware ? r.summary || 'Malicious package' : r.summary || 'The report has no short description.'} /></p>
          <div class="meta">
            <button class="id" title="Read the report" onclick={() => link(r.url)}><span class="vh">Read the report </span>{r.id}<Icon name="open" size={12} /></button>
            {#if r.cves.length}<span title={r.cves.join(', ')}>{r.cves[0]}{r.cves.length > 1 ? ` and ${r.cves.length - 1} more` : ''}</span>{/if}
            {#if fix(r)}<span class="fix">{fix(r)}</span>{/if}
          </div>
        </div>
      </li>
    {/each}
  </ul>
</section>

<style>
  ul { list-style: none; }
  li { display: grid; grid-template-columns: 70px minmax(0, 1fr); gap: 10px; padding: 11px 0; }
  li:first-child { padding-top: 2px; }
  li:last-child { padding-bottom: 0; }
  li + li { border-top: 1px solid color-mix(in srgb, var(--text) 10%, transparent); }
  .st { justify-self: start; height: 21px; padding: 0 8px; }
  .st:not(.bad, .held) { background: color-mix(in srgb, var(--text) 8%, transparent); }
  p { overflow-wrap: anywhere; text-wrap: pretty; line-height: 1.45; }
  .meta { display: flex; flex-wrap: wrap; align-items: center; gap: 2px 12px; margin-top: 4px; color: var(--text-2); font-size: 12px; }
  .id { display: inline-flex; align-items: center; gap: 4px; min-height: 20px; border-radius: 4px; color: var(--text-2); overflow-wrap: anywhere; text-decoration: underline; text-decoration-color: color-mix(in srgb, var(--text) 25%, transparent); text-underline-offset: 3px; }
  .id:hover { color: var(--text); text-decoration-color: currentColor; }
  .fix { color: var(--text); font-weight: 500; }
</style>
