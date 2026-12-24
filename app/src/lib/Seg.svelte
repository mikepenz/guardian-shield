<script lang="ts" generics="T extends string | number | boolean">
  import { glide } from './motion';
  // The thumb shows what `value` says, so a choice that was refused never looks taken.
  let { label, value, options, pick }: { label: string; value: T | null; options: readonly (readonly [T, string, ...unknown[]])[]; pick: (value: T) => void } = $props();
</script>

<div class="seg" role="group" aria-label={label} use:glide={'[aria-pressed="true"]'}>
  <span class="thumb" aria-hidden="true" hidden></span>
  {#each options as [id, name] (id)}<button type="button" aria-pressed={value === id} onclick={() => pick(id)}>{name}</button>{/each}
</div>
