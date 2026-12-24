<script lang="ts">
  import Icon from './Icon.svelte';
  import { go } from './state.svelte';
  import { folder, home } from './text';
  let { path }: { path: string } = $props();
</script>

<span class="place"><span class="m"><b>{folder(path)}</b><small title={home(path)}>{home(path)}</small></span><button class="icon" title="Open project" aria-label="Open project {folder(path)}" onclick={() => go('projects', path)}><Icon name="projects" size={16} /></button></span>
