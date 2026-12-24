<script lang="ts">
  let { text }: { text: string } = $props();
  // Reports mark names of functions and options with backticks. Every part stays plain text.
  const parts = $derived(text.split(/`+([^`\n]+)`+/));
</script>

{#each parts as part, i}{#if i % 2}<code>{part}</code>{:else}{part}{/if}{/each}

<style>
  code { padding: 0 4px; border-radius: 4px; background: color-mix(in srgb, var(--text) 8%, transparent); font-size: .9em; overflow-wrap: anywhere; }
</style>
