<script lang="ts">
  import type { Details } from '../api';
  import Icon from '../Icon.svelte';
  import { go } from '../state.svelte';
  import { folder, home, moment, plural } from '../text';

  /** `installed` for extensions and plugins, whose places are editors. */
  let { uses, versions, now, installed = false }: { uses: Details['uses']; versions: boolean; now: number; installed?: boolean } = $props();
  const FEW = 4;
  let all = $state(false);
  const recent = $derived([...uses].sort((a, b) => b.last - a.last));
  // Hiding a single row would save no space.
  const shown = $derived(all || recent.length <= FEW + 1 ? recent : recent.slice(0, FEW));
</script>

<section class="sec">
  <header><h3>{installed ? 'Installed in' : uses.length > 1 ? `Used in ${plural(uses.length, 'place')}` : 'Used by'}</h3>{#if uses.length}<span aria-hidden="true">Last seen</span>{/if}</header>
  {#if uses.length}
    <ul>
      {#each shown as u}
        <li>
          {#if u.project}
            <button class="row-use" title={home(u.project)} onclick={() => go('projects', u.project)}>
              <span class="m">
                <span class="name"><span class="vh">Open project </span><b>{folder(u.project)}</b>{#if versions}<small class="num">{u.version}</small>{/if}</span>
                {#if u.project.startsWith('/')}<span class="path"><bdi dir="ltr">{home(u.project)}</bdi></span>{/if}
              </span>
              <span class="when num"><span class="vh">last seen </span>{moment(u.last, now)}</span>
              <Icon name="chev" size={14} />
            </button>
          {:else}
            <div class="row-use">
              <span class="m"><span class="name"><b>No project known</b>{#if versions}<small class="num">{u.version}</small>{/if}</span></span>
              <span class="when num"><span class="vh">last seen </span>{moment(u.last, now)}</span>
              <span class="gap"></span>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if shown.length < recent.length || (all && recent.length > FEW + 1)}
      <button class="btn sm ghost more-uses" aria-expanded={all} onclick={() => (all = !all)}>{all ? 'Show fewer' : `Show all ${recent.length}`}<span class:up={all}><Icon name="down" size={14} /></span></button>
    {/if}
  {:else}<p class="nothing">{installed ? 'No editor has it now.' : 'Nothing on this Mac is known to use it.'}</p>{/if}
</section>

<style>
  ul { list-style: none; margin: 0 -8px; }
  li + li { margin-top: 2px; }
  .row-use { display: flex; align-items: center; gap: 10px; width: 100%; padding: 6px 8px; border-radius: 9px; }
  button.row-use:hover { background: color-mix(in srgb, var(--text) 7%, transparent); }
  button.row-use:focus-visible { outline-offset: -2px; }
  .m { flex: 1; min-width: 0; }
  .name { display: flex; align-items: baseline; gap: 8px; min-width: 0; }
  b { font-weight: 500; overflow-wrap: anywhere; min-width: 0; }
  small { color: var(--text-2); font-size: 12.5px; white-space: nowrap; }
  /* Cut at the start, so the folder itself stays readable. */
  .path { display: block; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; direction: rtl; text-align: left; color: var(--text-3); font-size: 12.5px; }
  .when { flex: none; color: var(--text-2); font-size: 12.5px; }
  .row-use :global(.ico) { color: var(--text-3); }
  .gap { width: 14px; flex: none; }
  .more-uses { margin: 4px 0 0 -11px; }
  .more-uses span { display: flex; }
  .up { transform: rotate(180deg); }
  .nothing { color: var(--text-2); }
</style>
