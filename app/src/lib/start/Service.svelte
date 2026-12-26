<script module lang="ts">
  import type { Step } from './step';
  export const step: Step = { id: 'service', name: 'Background service', done: (s) => s.service && s.trusted };
</script>

<script lang="ts">
  import { call, explain } from '../api';
  import Icon from '../Icon.svelte';
  import { switching, switchTo } from '../mode/mode.svelte';
  import { attempt } from './attempt.svelte';
  import Page from './Page.svelte';
  import type { Props } from './step';

  let { s }: Props = $props();
  const a = attempt();
  // Installing and trusting are two questions of macOS. The second can be left unanswered.
  const untrusted = $derived(s.installed && s.service && !s.trusted);
  const button = $derived(untrusted ? 'Trust' : s.installed ? 'Update' : 'Install');
  const why = $derived(!a.error || a.busy ? ''
    : a.error === 'cancelled' ? `You cancelled the password window. Nothing was changed. Press ${button} to try again.`
    : untrusted ? 'The service is installed, but its certificate isn’t trusted yet. Press Trust and confirm the window that macOS shows.'
    : `It didn’t work: ${explain(a.error)}. Press ${button} to try again. If it keeps failing, restart your Mac.`);
</script>

<Page title={untrusted ? 'Trust the certificate' : s.installed ? 'Update the background service' : 'Install the background service'}
  lead="It does the checking, also while this app is closed. To read what your tools ask for, it needs a certificate made only for this Mac.">
  <div class="card">
    <div class="row">{#if s.service}<Icon name="check" tone="ok" />{:else}<span class="n">1</span>{/if}<span class="m"><b>Install the service</b><small>macOS asks for an administrator’s name and password.</small></span>{#if s.service}<span class="st ok">Installed</span>{/if}</div>
    <div class="row">{#if s.trusted}<Icon name="check" tone="ok" />{:else}<span class="n">2</span>{/if}<span class="m"><b>Trust its certificate</b><small>macOS asks once more, to change which certificates it trusts.</small></span>{#if s.trusted}<span class="st ok">Trusted</span>{/if}</div>
  </div>
  <div class="callout"><Icon name="secrets" /><span>The certificate works only for package registries. It can’t be used to read your bank, your mail or any other site.</span></div>
  <div class="other">
    <span class="m"><b>Another way, without a certificate</b><small>Your tools ask a server on this Mac. Some things stop working. Not the usual way.</small></span>
    <button class="btn sm" disabled={a.busy || switching.busy} onclick={() => switchTo('local', !s.installed)}>Use a server…</button>
  </div>
  <div role="status">{#if why}<div class="callout held"><Icon name="warn" /><span>{why}</span></div>{:else if a.busy}<p class="wait">Answer the window that macOS shows.</p>{/if}</div>
  {#snippet actions()}<button class="btn primary" data-go aria-disabled={a.busy} onclick={() => a.run(() => call('install_service'))}>{a.busy ? 'Waiting for macOS…' : button}</button>{/snippet}
</Page>

<style>
  .card { margin-top: 22px; }
  .n { flex: none; display: grid; place-items: center; width: 18px; height: 18px; border-radius: 6px; background: var(--press); font-size: 11.5px; font-weight: 600; }
  .wait { margin: 14px 0; color: var(--text-3); }
  .other { display: flex; align-items: center; gap: 12px; margin: 14px 0; padding: 10px 14px; border: 1px dashed var(--line-2); border-radius: var(--r-m); }
  .other .m { flex: 1; min-width: 0; } .other b { display: block; font-weight: 500; } .other small { display: block; color: var(--text-3); font-size: 12.5px; }
</style>
