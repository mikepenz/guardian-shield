<script lang="ts">
  import type { SecretStep } from '../api';
  import Code from '../Code.svelte';
  import Icon from '../Icon.svelte';
  import { copy, fail } from '../state.svelte';
  let { steps }: { steps: SecretStep[] } = $props();
  // Words in backticks are commands or names from a file.
  const parts = (text: string) => text.split(/`([^`]*)`/);
</script>

<ol class="steps">
  {#each steps as step}
    <li>
      <p>{#each parts(step.text) as part, i}{#if i % 2}<code>{part}</code>{:else}{part}{/if}{/each}</p>
      {#if step.copy}
        <div class="copyable"><Code text={step.copy} /><button class="btn sm" aria-label="Copy: {step.copy}" onclick={() => copy(step.copy!, 'Text').catch(fail)}><Icon name="copy" size={14} />Copy</button></div>
      {/if}
    </li>
  {/each}
</ol>

<style>
  .steps { margin: 0; padding: 0; }
  p { text-wrap: pretty; overflow-wrap: anywhere; }
  .copyable { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 8px; }
  .copyable :global(.code) { flex: 1 1 260px; min-width: 0; margin: 0; }
</style>
