<script lang="ts">
  import type { Details, Report } from '../api';
  import Icon from '../Icon.svelte';
  import { level, split, WORD, worst } from '../text';

  /** `open` are the reports that count. Fewer than all only in a project, `where`, that some were marked for. */
  let { d, open, where }: { d: Details; open: Report[]; where: string } = $props();
  const n = $derived(open.length);
  const marked = $derived(d.reports.length - n);
  const settled = $derived(!n && !!marked);
  const malware = $derived(open.some((r) => r.malware));
  const top = $derived(worst(open));
  const serious = $derived(top === 'malware' || top === 'critical');
  const look = $derived(settled || d.versioned === false ? 'plain' : !n ? 'ok' : serious || top === 'high' ? 'bad' : top === 'medium' ? 'held' : top === 'low' ? 'low' : 'plain');
  /** A branch or a single commit, which no report can name. */
  const unreleased = $derived(d.versioned === false);
  const title = $derived(unreleased ? 'Not a released version' : malware ? 'Known malware' : settled ? `Nothing left to fix in ${where}` : !n ? 'No known problems' : `${n === 1 ? 'One known problem' : `${n} known problems`}${d.version ? '' : ' in this package'}`);
  const counts = $derived(n !== 1 ? split(open) : top === 'unrated' ? 'Not rated yet' : `Rated ${WORD[level(open[0])].toLowerCase()}`);
  /** No one version is free of every report, but what is left here has its fixes. */
  const apart = $derived(!d.update_to && !!marked && open.every((r) => r.fixed_in));
  /** Long versions, such as ones made from a commit, do not fit side by side. */
  const stacked = $derived(Math.max(d.version.length, d.update_to?.length ?? 0) > 12);
  const these = $derived(n === 1 ? 'this problem' : 'these problems');
</script>

<section class="verdict {look}" class:serious aria-label="Summary">
  <div class="say">
    <span class="mark"><Icon name={malware ? 'stop' : n || unreleased ? 'warn' : 'shieldok'} size={20} /></span>
    <div>
      <h3>{title}</h3>
      {#if unreleased}<p>Pinned to {d.version}. Reports of known problems cannot be matched with a branch or a commit.</p>
      {:else if malware}<p>{d.add_on ? open.find((r) => r.malware)?.summary || 'It is listed as malware.' : 'This was published to harm whoever installs it.'}</p>
      {:else if settled}<p>{marked === 1 ? 'Its one known problem is' : `All ${marked} known problems are`} marked as not relevant.</p>
      {:else if n}<p>{counts}{marked ? `. ${marked} more ${marked === 1 ? 'is' : 'are'} not relevant in ${where}.` : ''}</p>
      {:else if d.version}<p>Nothing is known against version {d.version}.</p>{/if}
    </div>
  </div>

  {#if d.version && n && (malware || (!apart && !d.add_on))}
    <div class="step" class:stacked>
      <div class="ver from"><small>You have</small><b class="num">{d.version}</b></div>
      <span class="join" aria-hidden="true"><Icon name={stacked ? 'down' : 'chev'} size={16} /></span>
      {#if malware}<div class="ver stop"><small>Do this</small><b>Remove it</b></div>
      {:else if d.update_to}<div class="ver to"><small>Update to</small><p><b class="num">{d.update_to}</b> <small>or later</small></p></div>
      {:else}<div class="ver none"><small>Update to</small><b>No fix yet</b></div>{/if}
    </div>
  {/if}

  {#if malware}<p class="next">{d.version ? 'Then replace' : 'Do not install it. If you did, remove it and replace'} every password and key it could read.</p>
  {:else if d.add_on && n}<p class="next">This is a warning, not a finding of malware. Whether to keep it is your choice.</p>
  {:else if d.version && n}<p class="next">{apart ? 'Each problem below names the version that fixes it.' : d.update_to ? `That fixes ${n === 1 ? 'this problem' : `all ${n} problems`}.` : `No version without ${these} is known. Look for a replacement.`}</p>{/if}
</section>

<style>
  .verdict { display: grid; gap: 10px; }
  .say { display: flex; align-items: center; gap: 12px; }
  .say > div { min-width: 0; }
  .mark { display: grid; place-items: center; flex: none; width: 38px; height: 38px; border-radius: 11px; background: var(--ok-soft); color: var(--ok); }
  .held .mark { background: var(--warn-soft); color: var(--warn); }
  .bad .mark { background: var(--bad-soft); color: var(--bad); }
  .plain .mark { background: color-mix(in srgb, var(--text) 8%, transparent); color: var(--text-2); }
  .serious .mark { background: var(--solid); color: var(--on-solid); }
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
  /* Green is where to go, so the version that has the problem is never green. */
  .low .from, .plain .from { background: color-mix(in srgb, var(--text) 7%, transparent); color: var(--text); }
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
