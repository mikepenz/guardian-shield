<script lang="ts">
  // How long a download is still kept open for an answer. Gone once it was refused.
  let { until }: { until: number } = $props();
  let now = $state(Date.now() / 1000);
  $effect(() => {
    const timer = setInterval(() => (now = Date.now() / 1000), 1000);
    return () => clearInterval(timer);
  });
  const left = $derived(Math.max(0, Math.ceil(until - now)));
</script>

{#if left}<span class="st held">Refused in {Math.floor(left / 60)}:{String(left % 60).padStart(2, '0')}</span>{/if}
