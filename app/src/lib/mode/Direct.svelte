<script lang="ts">
  // While tools ask the server on this Mac, their own connections to registries are closed. A kind can be let through.
  import type { Direct } from '../api';
  import Icon from '../Icon.svelte';
  import { unfold } from '../motion';
  import { act, app } from '../state.svelte';

  let { kinds }: { kinds: Direct[] } = $props();
  let open = $state(false);
  const on = $derived(kinds.filter((k) => k.on));
  const word = $derived(on.length ? `${on.length} let through` : 'None');
  const set = (k: Direct, value: number) => act(value ? `${k.name} may download unchecked` : `${k.name} is closed again`, 'set', { key: `direct:${k.ecosystem}`, value });
  /** Letting a kind through is a loosening, so it asks like the others do, and then the service asks the person. */
  const flip = (k: Direct) => k.on ? set(k, 0) : (app.sheet = {
    title: `Let ${k.name} download unchecked?`, bad: true, word: 'unchecked', button: 'Let through',
    text: `Tools for ${k.name} may reach the registry themselves. Nothing they download is checked, malware included. Other kinds stay closed.`,
    done: () => set(k, 1),
  });
</script>

<div class="row">
  <span class="m"><b>Let tools go to the registry directly</b><small>Unchecked. For tools that can’t ask the server yet.</small></span>
  <button class="btn sm" aria-expanded={open} onclick={() => (open = !open)}>{word}<span class="turn" class:open><Icon name="chev" size={13} /></span></button>
</div>
{#if open}
  <div class="reveal" transition:unfold>
  {#each kinds as k (k.ecosystem)}
    <div class="row inner">
      <span class="m"><b>{k.name}</b><small>{k.on ? 'Unchecked, straight from the registry' : k.served ? 'Asks the server, if its tools are set up' : 'Closed until you let it through'}</small></span>
      <button class="toggle" role="switch" aria-checked={k.on} aria-label="{k.name} downloads unchecked" onclick={() => flip(k)}></button>
    </div>
  {/each}
  </div>
{/if}

<style>
  .turn { display: inline-flex; transition: transform 120ms; }
  .turn.open { transform: rotate(90deg); }
</style>
