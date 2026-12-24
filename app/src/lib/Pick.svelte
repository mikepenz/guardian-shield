<script lang="ts">
  import Icon from './Icon.svelte';
  import type { ICONS } from './icons';
  interface Option { id: string; name: string; note?: string; n?: number }
  // Without `all` it is a plain choice: one of the options is always taken, and there is nothing to clear.
  let { label, all, value, options, pick, icon }: { label: string; all?: string; value: string; options: Option[]; pick: (id: string) => void; icon?: keyof typeof ICONS } = $props();
  const uid = $props.id();
  let open = $state(false), search = $state('');
  /** Which of the rows is marked. Enter takes it. */
  let at = $state(0);
  let box: HTMLDivElement | undefined = $state();
  let field: HTMLInputElement | undefined = $state();
  const current = $derived(options.find((o) => o.id === value));
  // One letter in, one letter out, so a place found here is the same place in the name. Accents don't count.
  const plain = (text: string) => Array.from({ length: text.length }, (_, i) => text[i].normalize('NFD')[0].toLowerCase()).join('');
  const typed = $derived(plain(search.normalize('NFC').trim()));
  const list = $derived([...(all ? [{ id: 'all', name: all } as Option] : []), ...options].map((o, key) => ({ ...o, key, name: o.name.normalize('NFC'), note: o.note?.normalize('NFC') })));
  // Names that start with the text, then names that hold it, then places that do. "All" comes after a real one that fits as well.
  const rows = $derived.by(() => {
    if (!typed) return list;
    const rank = (o: Option) => { const i = plain(o.name).indexOf(typed); return i === 0 ? 0 : i > 0 ? 1 : plain(o.note ?? '').includes(typed) ? 2 : 3; };
    return list.map((o) => ({ o, r: rank(o) + (o.id === 'all' ? 0.5 : 0) })).filter((x) => x.r < 3).sort((a, b) => a.r - b.r).map((x) => x.o);
  });
  const marked = $derived(rows[Math.min(at, rows.length - 1)]);
  const chosen = () => Math.max(0, list.findIndex((o) => o.id === value));
  // The field has the focus from the start, so the first letter typed is already part of the search.
  $effect(() => { field?.focus(); });
  $effect(() => { if (open && marked) box?.querySelector(`[id="${uid}-${marked.key}"]`)?.scrollIntoView({ block: 'nearest' }); });
  function show() { open = true; search = ''; at = chosen(); }
  function close(back = true) { open = false; search = ''; if (back) box?.querySelector('button')?.focus(); }
  function choose(id: string) { pick(id); close(); }
  function type() { at = field!.value.trim() ? 0 : chosen(); }
  function key(e: KeyboardEvent) {
    // While an accent or another script is being put together, the keys belong to that.
    if (!open || e.isComposing) return;
    if (e.key === 'Tab') return close(false);
    if (e.key === 'Escape') {
      e.stopPropagation();
      e.preventDefault();
      if (search) { search = ''; at = chosen(); field?.focus(); } else close();
      return;
    }
    // Enter here never sends the form around it.
    if (e.key === 'Enter' && e.target === field) { e.preventDefault(); if (marked) choose(marked.id); return; }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    if (rows.length) at = (Math.min(at, rows.length - 1) + (e.key === 'ArrowUp' ? -1 : 1) + rows.length) % rows.length;
  }
</script>

{#snippet found(text: string)}
  {@const i = typed ? plain(text).indexOf(typed) : -1}
  {#if i < 0}{text}{:else}{text.slice(0, i)}<mark>{text.slice(i, i + typed.length)}</mark>{text.slice(i + typed.length)}{/if}
{/snippet}

<svelte:window onpointerdown={(e) => { if (open && !box?.contains(e.target as Node)) close(false); }} />
<div class="pick" bind:this={box} onkeydown={key} role="presentation">
  <button type="button" class="btn sm" class:set={all && current} aria-haspopup="listbox" aria-expanded={open} aria-label="{label}: {current?.name ?? all}" onclick={() => (open ? close() : show())}>{#if icon}<Icon name={icon} size={14} tone="pre" />{/if}{current?.name ?? all}<Icon name="down" size={13} /></button>
  {#if all && current}<button type="button" class="clear" aria-label="Show {all.toLowerCase()}" onclick={() => pick('all')}><Icon name="close" size={12} /></button>{/if}
  {#if open}
    <!-- A click in the panel keeps the focus in the field. -->
    <div class="drop glass" class:narrow={!all} role="presentation" onmouseup={() => field?.focus()}>
      <input bind:this={field} type="text" class:idle={options.length <= 7 && !search} placeholder="Find" autocomplete="off" autocapitalize="off" spellcheck="false"
        role="combobox" aria-label="Find in {label.toLowerCase()}" aria-expanded="true" aria-autocomplete="list" aria-controls="{uid}-list" aria-activedescendant={marked ? `${uid}-${marked.key}` : undefined}
        bind:value={search} oninput={type} />
      <div id="{uid}-list" role="listbox" aria-label={label}>
        {#each rows as o (o.id)}
          <button type="button" tabindex="-1" role="option" id="{uid}-{o.key}" class:marked={o === marked} aria-selected={o.id === (current ? value : 'all')}
            onmousedown={(e) => e.preventDefault()} onpointermove={() => (at = rows.indexOf(o))} onclick={() => choose(o.id)}><span class="m"><b>{@render found(o.name)}</b>{#if o.note}<small>{@render found(o.note)}</small>{/if}</span>{#if o.n !== undefined}<span class="num">{o.n.toLocaleString('en-US')}</span>{/if}</button>
        {/each}
      </div>
      <p class="tag" role="status" hidden={!!rows.length}>{rows.length ? '' : `No match for “${search.trim()}”`}</p>
    </div>
  {/if}
</div>
