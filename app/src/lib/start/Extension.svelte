<script module lang="ts">
  import type { Step } from './step';
  export const step: Step = { id: 'extension', name: 'Network extension', done: (s) => s.extension === 'on' && !s.extension_old };
</script>

<script lang="ts">
  import { ask, explain } from '../api';
  import Icon from '../Icon.svelte';
  import { inspect, openSettings, toast } from '../state.svelte';
  import { attempt } from './attempt.svelte';
  import Page from './Page.svelte';
  import type { Props } from './step';

  let { s }: Props = $props();
  const a = attempt();
  /** macOS wants the extension to be allowed in System Settings first. */
  let allow = $state(false);
  let again = false, left = 0;
  async function turnOn() {
    await a.run(async () => { await ask('protection', { on: true }); toast('Protection is on'); });
    if (a.error === 'needs-approval' && !allow) allow = again = true;
  }
  // It may also be turned on elsewhere, so this page looks on its own.
  $effect(() => {
    let asking = false;
    const timer = setInterval(async () => {
      if (asking || a.busy) return;
      asking = true;
      await inspect();
      asking = false;
    }, 2000);
    return () => clearInterval(timer);
  });
  // Allowing it doesn't start it. So after a trip to System Settings, ask once more. Once, or a refusal would loop.
  function back() {
    if (!again || !left || Date.now() - left < 3000) return;
    again = false;
    void turnOn();
  }
  function open() {
    again = true;
    void openSettings();
  }
  const why = $derived(!a.error || a.busy ? ''
    : a.error === 'needs-approval' ? 'macOS says it isn’t allowed yet. Check that Guardian Shield is turned on under Network Extensions.'
    : a.error === 'needs-restart' ? 'Restart your Mac to finish. Then open Guardian Shield again, and it goes on from here.'
    : /permission denied/i.test(a.error) ? 'macOS didn’t get your permission. Press the button again and choose Allow.'
    : `It didn’t work: ${explain(a.error)}. Try again. If it keeps failing, restart your Mac.`);
  // The first time, the instructions say it all.
  let pressed = $state(false);
  const note = $derived(a.error === 'needs-approval' && !pressed ? '' : why);
</script>

<svelte:window onblur={() => (left = Date.now())} onfocus={back} />

<Page title={s.extension_old ? 'Update the network extension' : allow ? 'Allow it in System Settings' : 'Turn on the network extension'}
  lead={allow ? 'macOS only lets you do this yourself. Here is where to click.' : 'It sends package downloads to the check. It looks only at package registries, and everything else passes straight through. Nothing is checked until it’s on.'}>
  {#if allow}
    <ol class="steps">
      <li><p>Press <b>Open System Settings</b> below. You land in <b>General</b>, <b>Login Items &amp; Extensions</b>.</p></li>
      <li><p>Scroll to <b>Extensions</b>. Next to <b>Network Extensions</b>, click the <b>ⓘ</b> button.</p></li>
      <li><p>Turn on <b>Guardian Shield</b> and click <b>Done</b>. macOS may ask for your password or Touch ID.</p>
        <div class="mock card" aria-hidden="true"><small>Network Extensions</small><div class="row"><Icon name="shieldok" /><span class="m"><b>Guardian Shield</b></span><span class="on"></span></div></div></li>
      <li><p>Come back here. If macOS asks to add a proxy configuration, choose <b>Allow</b>.</p></li>
    </ol>
  {:else}
    <div class="card">
      <div class="row"><Icon name="settings" /><span class="m"><b>You may be sent to System Settings</b><small>To allow the extension. This page then shows you where to click.</small></span></div>
      <div class="row"><Icon name="check" /><span class="m"><b>macOS asks about a proxy configuration</b><small>Choose Allow. It is how package downloads reach the check.</small></span></div>
    </div>
  {/if}
  <div role="status">{#if note}<div class="callout held"><Icon name="warn" /><span>{note}</span></div>{:else if a.busy}<p class="wait">Waiting for macOS…</p>{/if}</div>
  {#snippet actions()}
    {#if allow}
      <button class="btn primary" onclick={open}><Icon name="open" size={15} />Open System Settings</button>
      <button class="btn" data-go aria-disabled={a.busy} onclick={() => { pressed = true; void turnOn(); }}>I’ve turned it on</button>
    {:else}
      <button class="btn primary" data-go aria-disabled={a.busy} onclick={turnOn}>{s.extension_old ? 'Update' : 'Turn on'}</button>
    {/if}
  {/snippet}
</Page>

<style>
  .card, .steps { margin-top: 22px; }
  .steps b { font-weight: 600; color: var(--text); }
  .steps li:last-child { padding-bottom: 0; }
  .mock { margin-top: 10px; max-width: 320px; }
  .mock small { display: block; padding: 8px 16px; border-bottom: 1px solid var(--line); color: var(--text-3); }
  .mock .row { min-height: 44px; }
  .on { position: relative; width: 34px; height: 20px; border-radius: 999px; background: var(--ok); }
  .on::after { content: ''; position: absolute; right: 2px; top: 2px; width: 16px; height: 16px; border-radius: 50%; background: #fff; }
  .wait { margin: 14px 0; color: var(--text-3); }
</style>
