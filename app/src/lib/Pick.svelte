<script lang="ts">
  import Icon from './Icon.svelte';
  interface Option { id: string; name: string; note?: string; n?: number }
  let { label, all, value, options, pick }: { label: string; all: string; value: string; options: Option[]; pick: (id: string) => void } = $props();
  let open = $state(false), search = $state('');
  let box: HTMLDivElement | undefined = $state();
  const rows = $derived([{ id: 'all', name: all } as Option, ...options].filter((o) => `${o.name} ${o.note ?? ''}`.toLowerCase().includes(search.toLowerCase())));
  const current = $derived(options.find((o) => o.id === value));
  $effect(() => { if (open) (box?.querySelector<HTMLElement>('input') ?? box?.querySelector<HTMLElement>('[aria-selected="true"]'))?.focus(); });
  function close(back = true) { open = false; search = ''; if (back) box?.querySelector('button')?.focus(); }
  function choose(id: string) { pick(id); close(); }
  function key(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === 'Escape') { e.stopPropagation(); close(); }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const all = [...box!.querySelectorAll<HTMLElement>('[role="option"]')], at = all.indexOf(document.activeElement as HTMLElement);
    all[(at + (e.key === 'ArrowUp' ? (at < 0 ? 0 : -1) : 1) + all.length) % all.length]?.focus();
  }
</script>

<svelte:window onpointerdown={(e) => { if (open && !box?.contains(e.target as Node)) close(false); }} />
<div class="pick" bind:this={box} onkeydown={key} role="presentation">
  <button type="button" class="btn sm" class:set={current} aria-haspopup="listbox" aria-expanded={open} aria-label="{label}: {current?.name ?? all}" onclick={() => (open ? close() : (open = true))}>{current?.name ?? all}<Icon name="down" size={13} /></button>
  {#if current}<button type="button" class="clear" aria-label="Show {all.toLowerCase()}" onclick={() => pick('all')}><Icon name="close" size={12} /></button>{/if}
  {#if open}
    <div class="drop glass">
      {#if options.length > 7}<input type="search" placeholder="Find" aria-label="Find in {label.toLowerCase()}" bind:value={search} />{/if}
      <div role="listbox" aria-label={label}>
        {#each rows as o (o.id)}
          <button type="button" role="option" aria-selected={o.id === (current ? value : 'all')} onclick={() => choose(o.id)}><span class="m"><b>{o.name}</b>{#if o.note}<small>{o.note}</small>{/if}</span>{#if o.n !== undefined}<span class="num">{o.n.toLocaleString('en-US')}</span>{/if}</button>
        {:else}<p class="tag">No match</p>{/each}
      </div>
    </div>
  {/if}
</div>
