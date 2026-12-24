<script lang="ts" module>
  import type { Report } from '../api';
  const ORDER = ['Malware', 'Critical', 'High', 'Medium', 'Low', 'Not rated'];
  export const rated = (r: Report) => (r.malware ? 'Malware' : r.severity === 'Unknown' ? 'Not rated' : r.severity);
  /** Worst first. */
  export const sorted = (all: Report[]) => [...all].sort((a, b) => ORDER.indexOf(rated(a)) - ORDER.indexOf(rated(b)));
</script>

<script lang="ts">
  import type { Details } from '../api';
  import Icon from '../Icon.svelte';
  import { tone } from '../text';

  let { d }: { d: Details } = $props();
  const n = $derived(d.reports.length);
  const malware = $derived(d.reports.some((r) => r.malware));
  const level = $derived(malware || d.reports.some((r) => tone(r) === 'bad') ? 'bad' : n ? 'held' : 'ok');
  const title = $derived(malware ? 'Known malware' : !n ? 'No known problems' : `${n === 1 ? 'One known problem' : `${n} known problems`}${d.version ? '' : ' in this package'}`);
  const counts = $derived.by(() => {
    const all = sorted(d.reports).map(rated);
    if (n === 1) return all[0] === 'Not rated' ? 'Not rated yet' : `Rated ${all[0].toLowerCase()}`;
    return [...new Set(all)].map((word) => `${all.filter((w) => w === word).length} ${word.toLowerCase()}`).join(', ');
  });
  /** Long versions, such as ones made from a commit, do not fit side by side. */
  const stacked = $derived(Math.max(d.version.length, d.update_to?.length ?? 0) > 12);
  const these = $derived(n === 1 ? 'this problem' : 'these problems');
</script>

<section class="verdict {level}" aria-label="Summary">
  <div class="say">
    <span class="mark"><Icon name={malware ? 'stop' : n ? 'warn' : 'shieldok'} size={20} /></span>
    <div>
      <h3>{title}</h3>
      {#if malware}<p>This was published to harm whoever installs it.</p>
      {:else if n}<p>{counts}</p>
      {:else if d.version}<p>Nothing is known against version {d.version}.</p>{/if}
    </div>
  </div>

  {#if d.version && n}
    <div class="step" class:stacked>
      <div class="ver from"><small>You have</small><b class="num">{d.version}</b></div>
      <span class="join" aria-hidden="true"><Icon name={stacked ? 'down' : 'chev'} size={16} /></span>
      {#if malware}<div class="ver stop"><small>Do this</small><b>Remove it</b></div>
      {:else if d.update_to}<div class="ver to"><small>Update to</small><p><b class="num">{d.update_to}</b> <small>or later</small></p></div>
      {:else}<div class="ver none"><small>Update to</small><b>No fix yet</b></div>{/if}
    </div>
  {/if}

  {#if malware}<p class="next">{d.version ? 'Then replace' : 'Do not install it. If you did, remove it and replace'} every password and key it could read.</p>
  {:else if d.version && n}<p class="next">{d.update_to ? `That fixes ${n === 1 ? 'this problem' : `all ${n} problems`}.` : `No version without ${these} is known. Look for a replacement.`}</p>{/if}
</section>

<style>
  .verdict { display: grid; gap: 10px; }
  .say { display: flex; align-items: center; gap: 12px; }
  .say > div { min-width: 0; }
  .mark { display: grid; place-items: center; flex: none; width: 38px; height: 38px; border-radius: 11px; background: var(--ok-soft); color: var(--ok); }
  .held .mark { background: var(--warn-soft); color: var(--warn); }
  .bad .mark { background: var(--bad-soft); color: var(--bad); }
  h3 { font-size: 15px; line-height: 1.3; }
  .say p { color: var(--text-2); font-size: 13px; overflow-wrap: anywhere; }

  .step { display: grid; grid-template-columns: minmax(0, 1fr) 28px minmax(0, 1fr); align-items: stretch; }
  .ver { display: flex; flex-direction: column; align-items: flex-start; padding: 9px 13px 10px; border-radius: var(--r-m); border: 1px solid transparent; }
  .ver p { overflow-wrap: anywhere; }
  .ver p small { white-space: nowrap; }
  .ver small { font-size: 12px; font-weight: 500; }
  .ver b { font: 600 22px/1.3 var(--sans); overflow-wrap: anywhere; }
  .from { background: var(--warn-soft); color: var(--warn); }
  .bad .from { background: var(--bad-soft); color: var(--bad); }
  .to { background: var(--ok-soft); color: var(--ok); border-color: color-mix(in srgb, var(--ok) 45%, transparent); }
  .stop { border-color: color-mix(in srgb, var(--bad) 60%, transparent); color: var(--bad); }
  .stop b, .none b { font-size: 18px; line-height: 29px; }
  .none { border: 1px dashed color-mix(in srgb, var(--text) 30%, transparent); color: var(--text-2); }
  .join { display: grid; place-items: center; color: var(--text-3); }
  .stacked { grid-template-columns: minmax(0, 1fr); }
  .stacked .join { height: 24px; }
  .stacked b { font-size: 17px; }
  .next { font-size: 13px; color: var(--text-2); text-wrap: pretty; }
  .bad .next { color: var(--text); }
</style>
