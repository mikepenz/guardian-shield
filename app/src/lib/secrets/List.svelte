<script lang="ts">
  // One stop for Tab. Arrow keys, Home and End move in it, and the details follow.
  import { tick } from 'svelte';
  import Level from '../Level.svelte';
  import { row, type Group } from './list';

  let { groups, current, gone, choose }: { groups: Group[]; current: string; gone: Set<string>; choose: (id: string) => void } = $props();
  let box: HTMLDivElement | undefined = $state();
  const ids = $derived(groups.flatMap((g) => g.of.map((s) => s.finding.id)));

  export const focus = () => box?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  async function arrows(e: KeyboardEvent) {
    const at = ids.indexOf(current);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: ids.length - 1 }[e.key];
    if (to === undefined || e.metaKey) return;
    e.preventDefault();
    choose(ids[Math.max(0, Math.min(ids.length - 1, to))]);
    await tick();
    focus();
  }
</script>

<div class="card list" role="listbox" tabindex="-1" aria-label="Secrets" bind:this={box} onkeydown={arrows}>
  {#each groups as g (g.id)}
    <div class="place-group" role="group" aria-label={g.note || g.title}>
      <div class="of" aria-hidden="true"><b>{g.title}</b>{#if g.note && g.note !== g.title}<small>{g.note}</small>{/if}</div>
      {#each g.of as { finding: f } (f.id)}
        {@const r = row(f)}
        <button class="row" class:gone={gone.has(f.id)} role="option" aria-selected={f.id === current} tabindex={f.id === current ? 0 : -1} onclick={() => choose(f.id)}>
          <span class="top"><b>{r.name}</b>{#if !gone.has(f.id)}<Level level={f.severity} />{/if}</span>
          {#each r.about as line}<small>{line}</small>{/each}
          {#if f.others_can_read && !gone.has(f.id)}<small class="others">Other accounts can read this file</small>{/if}
        </button>
      {/each}
    </div>
  {/each}
</div>

<style>
  .place-group + .place-group { border-top: 1px solid var(--line-2); }
  .of { padding: 10px 16px 7px; border-bottom: 1px solid var(--line); background: var(--subtle); overflow-wrap: anywhere; }
  :global(html[data-dark]) .of { background: var(--surface); }
  .of b { display: block; font-size: 12.5px; font-weight: 600; }
  .of small { display: block; color: var(--text-3); font-size: 12px; }
  /* The level shares the first line only, so long keys have the whole width. */
  .row { display: block; scroll-margin: 60px 0 12px; overflow-wrap: anywhere; }
  .top { display: flex; align-items: flex-start; justify-content: space-between; gap: 10px; }
  b { min-width: 0; font-weight: 500; }
  small { display: block; color: var(--text-3); font-size: 12.5px; }
  small.others { color: var(--warn); }
  .gone b { color: var(--text-2); }
</style>
