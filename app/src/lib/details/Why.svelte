<script lang="ts">
  import Icon from '../Icon.svelte';
  import { folder, home, relation } from '../text';
  // Asks what a mark needs: the project, if there are several, and why. The reason stays with the mark, for whoever looks at it later.
  let { name, projects, save, cancel }: { name: string; projects: string[]; save: (project: string, reason: string) => void; cancel: () => void } = $props();
  const uid = $props.id();
  const PRESETS = ['Only used while building', 'The affected part isn’t used', 'Can’t be reached from outside'];
  let picked = $state('');
  const project = $derived(picked || (projects.length === 1 ? projects[0] : ''));
  /** One of the presets, or '' for their own words. */
  let choice = $state<string | null>(null), own = $state('');
  const reason = $derived(choice === '' ? own.trim() : (choice ?? ''));
  // The first choice has the focus, and the whole question is in view, not only that choice.
  const first = (node: HTMLElement, at: number) => { if (at) return; node.focus({ preventScroll: true }); queueMicrotask(() => node.closest('form')?.scrollIntoView({ block: 'nearest' })); };
</script>

<form class="why" aria-labelledby="{uid}-ask" onsubmit={(e) => { e.preventDefault(); if (project && reason) save(project, reason); }}>
  {#if !project}
    <p id="{uid}-ask"><b>In which project is {name} not relevant?</b></p>
    <ul>
      {#each projects as p, i (p)}
        <li><button type="button" class="where" use:first={i} onclick={() => (picked = p)}><span><b>{folder(p)}</b><small>{home(p)}</small></span><Icon name="chev" size={14} /></button></li>
      {/each}
    </ul>
    <div class="acts"><button type="button" class="btn sm ghost" onclick={cancel}>Cancel</button></div>
  {:else}
    <p id="{uid}-ask"><b>Why is {name} not relevant?</b></p>
    <p class="scope" id="{uid}-scope">This holds for every version of {name} {relation(project) ? `in the folder ${folder(project)}.` : `in ${folder(project)}, its worktrees and scratch folders.`}</p>
    <div role="radiogroup" aria-labelledby="{uid}-ask" aria-describedby="{uid}-scope">
      {#each PRESETS as preset, i}<label><input type="radio" name={uid} value={preset} bind:group={choice} use:first={i} /><span>{preset}</span></label>{/each}
      <label><input type="radio" name={uid} value="" bind:group={choice} aria-label="In your own words" /><input type="text" maxlength="200" placeholder="In your own words" aria-label="Your own reason" autocomplete="off" bind:value={own} oninput={() => (choice = '')} onclick={() => (choice = '')} /></label>
    </div>
    <div class="acts"><button class="btn sm primary" disabled={!reason}>Mark as not relevant</button><button type="button" class="btn sm ghost" onclick={cancel}>Cancel</button></div>
  {/if}
</form>

<style>
  .why { display: grid; gap: 10px; padding: 12px 13px 13px; border: 1px solid var(--line-2); border-radius: var(--r-m); background: color-mix(in srgb, var(--raised) 75%, transparent); overflow-wrap: anywhere; }
  b { font-weight: 600; }
  .scope { margin-top: -6px; color: var(--text-2); font-size: 12.5px; }
  label { display: flex; align-items: center; gap: 9px; min-height: 26px; cursor: pointer; }
  input[type="radio"] { flex: none; width: 14px; height: 14px; margin: 0; accent-color: var(--accent); }
  input[type="text"] { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--line-2); border-radius: 8px; background: var(--surface); }
  ul { list-style: none; max-height: 196px; overflow-y: auto; margin: -2px -6px; padding: 2px; }
  .where { display: flex; align-items: center; gap: 10px; width: 100%; padding: 5px 7px; border-radius: 8px; }
  .where:hover { background: color-mix(in srgb, var(--text) 7%, transparent); }
  .where:focus-visible { outline-offset: -2px; }
  .where span { flex: 1; min-width: 0; }
  .where b { display: block; font-weight: 500; }
  .where small { display: block; color: var(--text-3); font-size: 12px; }
  .where :global(.ico) { color: var(--text-3); }
</style>
