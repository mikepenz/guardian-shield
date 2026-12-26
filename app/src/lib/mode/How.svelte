<script lang="ts">
  // The choice of how downloads are checked, what it means, and the state of the server on this Mac.
  import type { Settings } from '../api';
  import Icon from '../Icon.svelte';
  import { app, outdated } from '../state.svelte';
  import Direct from './Direct.svelte';
  import { losses, modeOf, served, where } from './mode';
  import { switching, switchTo } from './mode.svelte';

  let { s }: { s: Settings } = $props();
  const setup = $derived(app.setup);
  const mode = $derived(modeOf(setup));
  const local = $derived(served(setup));
  const taken = $derived(!!app.data?.status.port_taken);
  const set = $derived(setup?.tools.filter((t) => t.server).map((t) => t.name) ?? []);
  const busy = $derived(switching.busy || app.updating);
</script>

{#snippet pick(on: boolean, title: string, text: string, to: 'certificate' | 'local')}
  <div class="row way" class:on>
    <i class="dot" aria-hidden="true"></i>
    <span class="m"><b>{title}</b><small>{text}</small></span>
    {#if on}<span class="st ok"><Icon name="check" size={13} />In use</span>
    {:else}<button class="btn sm" disabled={busy || outdated()} onclick={() => switchTo(to)}>{busy ? 'Waiting…' : 'Switch…'}</button>{/if}
  </div>
{/snippet}

<section class="sec">
  <header><h3>How downloads are checked</h3>{#if switching.busy}<span role="status">Waiting for macOS…</span>{/if}</header>
  <div class="card">
    {@render pick(!local, 'A certificate that macOS trusts', 'Guardian Shield reads what your tools download through a certificate made for this Mac. Every tool works.', 'certificate')}
    {@render pick(local, 'A server on this Mac', 'Your tools are told to ask 127.0.0.1. macOS trusts nothing of ours. Some things stop working.', 'local')}
  </div>
  {#if local}
    <div class="card status">
      <div class="row">
        <span class="m"><b>Tools ask <code class="addr">{where(setup?.address)}</code></b><small>{taken ? 'Another program holds this port, so it may answer your tools instead.' : 'macOS keeps the port for it, also while the service restarts.'}</small></span>
        <span class="st {taken ? 'bad' : 'ok'}"><Icon name={taken ? 'warn' : 'check'} size={13} />{taken ? 'Port taken' : 'Port held'}</span>
      </div>
      <div class="row">
        <span class="m"><b>{mode === 'local' ? 'Encrypted with https' : 'Not encrypted'}</b><small>{mode === 'local' ? 'Tools can tell that the server is the one of Guardian Shield.' : 'Tools can’t tell who answers. Whatever gets the port while the service is gone can hand them any package.'}</small></span>
        {#if mode === 'local'}<button class="btn sm" disabled={busy} onclick={() => switchTo('local-plain')}>Turn off https…</button>
        {:else}<button class="btn sm primary" disabled={busy} onclick={() => switchTo('local')}>Use https again…</button>{/if}
      </div>
      {#if set.length}<div class="row"><span class="m"><b>Set up for it</b><small>{set.join(', ')}</small></span></div>{/if}
      {#if s.direct?.length}<Direct kinds={s.direct} />{/if}
    </div>
    {#if taken}<div class="callout bad" role="alert"><Icon name="warn" /><span>Downloads are at risk. To get another port, switch back to the certificate, then to the server again.</span></div>{/if}
  {/if}
  <h4 class="label">{local ? 'What doesn’t work now' : 'What stops working with a server on this Mac'}</h4>
  <div class="card losses">
    {#each losses(mode) as l (l.id)}<div class="row"><span class="m"><b>{l.title}</b><small>{l.text}</small></span></div>{/each}
    <div class="row same"><span class="m"><b>Containers</b><small>They are checked as before.</small></span></div>
  </div>
</section>

<style>
  .way { align-items: flex-start; padding: 12px 16px; }
  .way .m { padding-top: 1px; }
  .way > :global(.st), .way > :global(.btn) { margin-top: 2px; }
  .dot { flex: none; width: 16px; height: 16px; margin-top: 3px; border-radius: 50%; border: 1.5px solid var(--line-2); background: var(--surface); }
  .way.on .dot { border: 5px solid var(--accent); }
  .status { margin-top: 10px; }
  .addr { padding: 1px 7px; border-radius: 6px; background: var(--press); font-weight: 500; }
  .label { margin: 18px 0 8px; color: var(--text-3); font-size: 12.5px; font-weight: 500; }
  .same small { color: var(--text-3); }
  .callout { margin: 10px 0 0; }
</style>
