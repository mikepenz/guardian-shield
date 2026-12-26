<script lang="ts">
  // A package name that breaks at its separators and not in the middle of a word. A Maven name is group:artifact,
  // and its group is the quieter part.
  let { text, dim = true }: { text: string; dim?: boolean } = $props();
  const colon = $derived(dim ? text.indexOf(':') : -1);
  const cut = (s: string) => s.split(/(?<=[:./@_-])/);
</script>{#if colon > 0}<span class="maven-group">{#each cut(text.slice(0, colon + 1)) as part}{part}<wbr />{/each}</span>{#each cut(text.slice(colon + 1)) as part}{part}<wbr />{/each}{:else}{#each cut(text) as part}{part}<wbr />{/each}{/if}

<style>
  .maven-group { color: var(--text-2); font-weight: 400; }
</style>
