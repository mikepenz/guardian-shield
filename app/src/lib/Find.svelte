<script lang="ts">
  // The search box above a list. What it finds is up to the list, with `fits` of lib/text.
  import Icon from './Icon.svelte';
  let { label, value = $bindable('') }: { label: string; value?: string } = $props();
</script>

<label class="search"><Icon name="search" size={15} /><input type="search" placeholder={label} aria-label={label} bind:value /></label>
