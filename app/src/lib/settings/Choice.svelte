<script lang="ts">
  // One question about every kind of package: a switch for all of them, and a list below it for those that differ.
  import type { Choice } from '../api';
  import Icon from '../Icon.svelte';
  import { unfold } from '../motion';

  let { title, text, all, one, every }: { title: string; text: string; all: Choice[]; one: (c: Choice) => unknown; every?: (on: boolean) => unknown } = $props();
  let open = $state(false);
  const list = (cs: Choice[]) => (cs.length > 2 ? `${cs.length} kinds` : cs.map((c) => c.name).join(' and '));
  const on = $derived(all.filter((c) => c.on));
  const full = $derived(on.length === all.length);
  const differs = $derived(!on.length || full ? '' : on.length <= all.length / 2 ? `Only ${list(on)}` : `All but ${list(all.filter((c) => !c.on))}`);
  const flip = () => (every ? every(!full) : one(all[0]));
</script>

<div class="row">
  <span class="m"><b>{title}</b><small>{text}</small></span>
  {#if every}<button class="btn sm" aria-expanded={open} onclick={() => (open = !open)}>{differs || 'By kind'}<span class="turn" class:open><Icon name="chev" size={13} /></span></button>{/if}
  <button class="toggle" role="switch" aria-checked={full} aria-label={title} onclick={flip}></button>
</div>
{#if open}
  <div class="reveal" transition:unfold>
  {#each all as c (c.ecosystem)}
    <div class="row sub"><span class="m"><b>{c.name}</b>{#if c.text}<small>{c.text}</small>{/if}</span><button class="toggle" role="switch" aria-checked={c.on} aria-label="{title}: {c.name}" onclick={() => one(c)}></button></div>
  {/each}
  </div>
{/if}

<style>
  .sub { padding-left: 32px; }
  .turn { display: inline-flex; transition: transform 120ms; }
  .turn.open { transform: rotate(90deg); }
</style>
