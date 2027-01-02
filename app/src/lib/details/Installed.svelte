<script lang="ts">
  // Where the editors have an extension or plugin, as the app finds it now.
  import { call, type Copy, type Details } from '../api';
  import Icon from '../Icon.svelte';
  import { app, fail, go } from '../state.svelte';
  import { date, home, plural } from '../text';
  import Uses from './Uses.svelte';

  let { d }: { d: Details } = $props();
  let copies = $state<Copy[] | null>(null);
  $effect(() => {
    void app.version;
    let current = true;
    const about = { ecosystem: d.ecosystem, package: d.package, version: d.version };
    void call<Copy[]>('installed_extensions', about).then((all) => { if (current) copies = all; }).catch(() => { if (current) copies = []; });
    return () => { current = false; };
  });
</script>

{#if copies?.length}
  <section class="sec">
    <header><h3>{copies.length > 1 ? `Installed in ${plural(copies.length, 'place')}` : 'Installed in'}</h3></header>
    <ul>
      {#each copies as c (`${c.editor} ${c.folder} ${c.version}`)}
        <li>
          <button class="where" title="Show all of {c.editor}" onclick={() => go('projects', c.editor)}><b>{c.editor}</b></button>
          <small>{[d.version ? '' : c.version, c.installed ? `Installed ${date(c.installed)}` : '', c.from_file ? 'from a file' : ''].filter(Boolean).join(', ')}</small>
          <span class="path">{home(c.folder)}</span>
          <button class="btn sm" onclick={() => call('show_folder', { path: c.folder }).catch(fail)}><Icon name="projects" size={14} />Show in Finder</button>
        </li>
      {/each}
    </ul>
  </section>
{:else if copies}
  <!-- Nothing there now: what the service was told last. -->
  <Uses uses={d.uses} versions={!d.version} installed now={app.data?.now ?? Math.floor(Date.now() / 1000)} />
{/if}

<style>
  ul { list-style: none; }
  li { display: grid; justify-items: start; gap: 2px; }
  li + li { margin-top: 12px; }
  b { font-weight: 500; overflow-wrap: anywhere; }
  small { color: var(--text-2); font-size: 12.5px; }
  .path { color: var(--text-3); font-size: 12.5px; overflow-wrap: anywhere; user-select: text; }
  li .btn { margin-top: 4px; }
</style>
