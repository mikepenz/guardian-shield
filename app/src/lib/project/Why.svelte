<script lang="ts">
  // Asks why a problem is not relevant. The reason stays with the mark, for whoever looks at it later.
  let { name, scope, save, cancel }: { name: string; scope: string; save: (reason: string) => void; cancel: () => void } = $props();
  const uid = $props.id();
  const PRESETS = ['Only used while building', 'The affected part isn’t used', 'Can’t be reached from outside'];
  /** One of the presets, or '' for their own words. */
  let choice = $state<string | null>(null), own = $state('');
  const reason = $derived(choice === '' ? own.trim() : (choice ?? ''));
  // The first choice has the focus, and the whole question is in view, not only that choice.
  const first = (input: HTMLInputElement, at: number) => { if (at) return; input.focus({ preventScroll: true }); queueMicrotask(() => input.form?.scrollIntoView({ block: 'nearest' })); };
</script>

<!-- Escape from any of its fields closes it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form class="why" aria-labelledby="{uid}-ask" onsubmit={(e) => { e.preventDefault(); if (reason) save(reason); }} onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); cancel(); } }}>
  <p id="{uid}-ask"><b>Why is {name} not relevant?</b></p>
  <p class="scope" id="{uid}-scope">{scope}</p>
  <div role="radiogroup" aria-labelledby="{uid}-ask" aria-describedby="{uid}-scope">
    {#each PRESETS as preset, i}<label><input type="radio" name={uid} value={preset} bind:group={choice} use:first={i} /><span>{preset}</span></label>{/each}
    <label><input type="radio" name={uid} value="" bind:group={choice} aria-label="In your own words" /><input type="text" maxlength="200" placeholder="In your own words" aria-label="Your own reason" autocomplete="off" bind:value={own} oninput={() => (choice = '')} onclick={() => (choice = '')} /></label>
  </div>
  <div class="acts"><button class="btn sm primary" disabled={!reason}>Mark as not relevant</button><button type="button" class="btn sm ghost" onclick={cancel}>Cancel</button></div>
</form>

<style>
  .why { display: grid; gap: 10px; padding: 13px 16px 14px; border-top: 1px solid var(--line); background: var(--subtle); overflow-wrap: anywhere; }
  :global(html[data-dark]) .why { background: var(--hover); }
  b { font-weight: 600; }
  .scope { margin-top: -8px; color: var(--text-2); font-size: 12.5px; }
  label { display: flex; align-items: center; gap: 9px; min-height: 26px; cursor: pointer; }
  input[type="radio"] { flex: none; width: 14px; height: 14px; margin: 0; accent-color: var(--accent); }
  input[type="text"] { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--line-2); border-radius: 8px; background: var(--surface); }
</style>
