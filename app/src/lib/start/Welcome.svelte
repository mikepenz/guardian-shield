<script module lang="ts">
  import type { Step } from './step';
  export const step: Step = { id: 'welcome', name: 'Welcome', done: (s) => s.installed || s.trusted };
</script>

<script lang="ts">
  import Icon from '../Icon.svelte';
  import { app } from '../state.svelte';
  import Page from './Page.svelte';
  import type { Props } from './step';

  let { next }: Props = $props();
  // Before the service runs, nothing was seen yet.
  const kinds = $derived(app.data?.lanes.map((l) => l.name) ?? ['Gradle', 'npm']);
  const PATHS = [['ok', 'check', 'Passed on'], ['held', 'approvals', 'New: waits 7 days'], ['bad', 'stop', 'Malware: blocked']] as const;
</script>

<Page title="Packages are checked before they reach your Mac." lead="Guardian Shield sits between your developer tools and the places they download from.">
  <figure class="card">
    <figcaption class="vh">A package from {kinds.join(' or ')} is checked first. Then it is passed on to your Mac, waits 7 days because it is new, or is blocked because it is known malware.</figcaption>
    <div class="flow" aria-hidden="true">
      <small>{kinds.join(', ')}</small><span class="gate top"><Icon name="shield" size={30} /></span><small class="right">Your Mac</small>
      {#each PATHS as [tone, icon, text], i}
        <span class="way in" style="--i:{i}"><Icon name="packages" size={19} /><i></i></span>
        <span class="gate {tone}" style="--i:{i}"><Icon name={icon} size={17} /></span>
        <span class="way {tone}" style="--i:{i}"><b>{text}</b>{#if tone === 'ok'}<i></i><Icon name="mac" size={26} />{/if}</span>
      {/each}
    </div>
  </figure>
  <p class="fine">Setting up takes a few minutes. Everything it changes can be undone.</p>
  {#snippet actions()}<button class="btn primary" data-go onclick={next}>Set up</button>{/snippet}
</Page>

<style>
  figure { margin: 24px 0 14px; padding: 18px 18px 14px; }
  .flow { display: grid; grid-template-columns: minmax(0, 1fr) 46px minmax(0, 1.25fr); align-items: center; row-gap: 0; }
  small { align-self: start; color: var(--text-3); font-size: 12.5px; line-height: 1.3; padding-bottom: 10px; } .right { text-align: right; }
  .gate { align-self: stretch; display: grid; place-items: center; background: var(--press); min-height: 46px; }
  .gate.top { border-radius: 12px 12px 0 0; color: var(--accent); padding: 8px 0 4px; } .gate:nth-last-child(2) { border-radius: 0 0 12px 12px; }
  .gate.ok { color: var(--ok); } .gate.held { color: var(--warn); } .gate.bad { color: var(--bad); }
  .way { display: flex; align-items: center; gap: 10px; min-width: 0; color: var(--text-3); }
  .way i { flex: 1; height: 2px; border-radius: 2px; background: var(--line-2); transform-origin: left; }
  .way.ok, .way.held, .way.bad { padding-left: 12px; color: var(--text); }
  b { font-weight: 500; font-size: 13px; white-space: nowrap; }
  .way.ok i { background: var(--ok); } .way.ok b { color: var(--ok); } .way.held b { color: var(--warn); } .way.bad b { color: var(--bad); }
  .fine { color: var(--text-3); font-size: 12.5px; }
  /* The smallest window still shows the button. */
  @container win (max-height: 600px) { figure { margin: 14px 0 10px; padding: 10px 14px; } .gate { min-height: 34px; } .fine { display: none; } }
  @media (prefers-reduced-motion: no-preference) {
    .way i { animation: reach var(--d-l) var(--out) calc(var(--i) * var(--d-s)) backwards; }
    @keyframes reach { from { transform: scaleX(0); } }
  }
</style>
