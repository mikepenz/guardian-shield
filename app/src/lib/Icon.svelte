<script lang="ts">
  import { ICONS } from './icons';
  let { name, size = 18, tone = '' }: { name: keyof typeof ICONS; size?: number; tone?: string } = $props();
</script>

<!-- eslint-disable-next-line svelte/no-at-html-tags: our own constant drawings -->
<svg class="ico {tone}" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">{@html ICONS[name]}</svg>
