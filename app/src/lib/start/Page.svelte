<script lang="ts">
  import type { Snippet } from 'svelte';

  let { title, lead, children, actions, later }: { title: string; lead: string; children?: Snippet; actions: Snippet; later?: () => void } = $props();
  // A new heading takes the focus, also for the keyboard and for VoiceOver. Only new words move it, not new state.
  let heading: HTMLHeadingElement;
  const words = $derived(title);
  $effect(() => { void words; heading.focus({ preventScroll: true }); });
</script>

<h1 tabindex="-1" bind:this={heading}>{title}</h1>
<p class="lead">{lead}</p>
{@render children?.()}
<div class="acts">
  {@render actions()}
  {#if later}<button class="btn ghost" onclick={later}>Not now</button>{/if}
</div>

<style>
  h1:focus { outline: 0; }
  .lead { margin-top: 10px; }
  /* A button that works stays focused, so it isn't disabled. */
  .acts :global(.btn[aria-disabled='true']) { opacity: .5; cursor: default; }
</style>
