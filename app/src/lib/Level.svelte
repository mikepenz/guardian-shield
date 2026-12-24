<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  import { WORD, type Level } from './text';
  // The two worst are solid and have a sign of their own, so they don't rely on color.
  let { level, title, children }: { level: Level; title?: string; children?: Snippet } = $props();
</script>

<span class="st {level}" {title}>{#if level === 'malware' || level === 'critical'}<Icon name={level === 'malware' ? 'malware' : 'warn'} size={12} />{/if}{#if children}{@render children()}{:else}{WORD[level]}{/if}</span>
