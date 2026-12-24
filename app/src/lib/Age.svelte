<script lang="ts">
  import { app } from './state.svelte';
  let { published, small = false }: { published: number | null; small?: boolean } = $props();
  const days = $derived(app.data?.status.wait_days ?? 7);
  const at = $derived(published === null ? 0 : Math.min(98, ((app.data!.now - published) / (days * 86_400)) * 87.5));
</script>

<span class="age" class:done={at >= 87.5}><i class="f" style="width:{at}%"></i><i class="p" style="left:{Math.max(1.5, at)}%"></i><i class="g"></i></span>
<div class="agecap" class:small><span>Just published</span><span>{days} days</span></div>
