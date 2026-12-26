<script lang="ts">
  // A package name that breaks at its separators and not in the middle of a word. A Maven name is group:artifact,
  // and its group is the quieter part. With `short` it is one line, and when it does not fit the middle gives way:
  // org.jetbrains.kotlin…gradle.plugin. The end of a name says the most, so the last two parts always stay.
  let { text, dim = true, short = false }: { text: string; dim?: boolean; short?: boolean } = $props();
  const colon = $derived(dim || short ? text.indexOf(':') : -1);
  const cut = (s: string) => s.split(/(?<=[:./@_-])/);
  const seps = $derived([...text.matchAll(/[:./-]/g)].map((m) => m.index ?? 0));
  const keep = $derived(seps.length >= 2 ? seps[seps.length - 2] + 1 : 0);
  const front = $derived(text.slice(0, keep)), back = $derived(text.slice(keep));
  const group = $derived(colon >= 0 && colon < keep ? colon + 1 : 0);
</script>{#if short}<span class="nm-short" title={text}>{#if front}<span class="nm-front">{#if group}<span class="nm-group">{front.slice(0, group)}</span>{front.slice(group)}{:else}{front}{/if}</span>{/if}<span class="nm-end">{back}</span></span>{:else if colon > 0}<span class="nm-group">{#each cut(text.slice(0, colon + 1)) as part}{part}<wbr />{/each}</span>{#each cut(text.slice(colon + 1)) as part}{part}<wbr />{/each}{:else}{#each cut(text) as part}{part}<wbr />{/each}{/if}

<style>
  .nm-group { color: var(--text-2); font-weight: 400; }
  .nm-short { display: flex; min-width: 0; white-space: nowrap; }
  .nm-front { flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .nm-end { flex: 0 0 auto; }
</style>
