<script lang="ts">
  import Name from '../Name.svelte';
  // What a person never wants on this Mac, whatever else is allowed.
  import type { Settings } from '../api';
  import { act, deny } from '../state.svelte';
  import PackageForm from './PackageForm.svelte';

  let { denied }: { denied: Settings['trusted'] } = $props();
  let open = $state(false);
  const allow = (t: Settings['trusted'][number]) => act(`${t.pattern} can be used again`, 'rule', { kind: 'deny', ecosystem: t.ecosystem, pattern: t.pattern, on: false });
</script>

<section class="sec">
  <header><h3>Never allow</h3></header>
  <div class="card">
    {#each denied as t (`${t.ecosystem} ${t.pattern}`)}
      <div class="row"><span class="m"><b><Name text={t.pattern} /></b><small>{t.name}</small></span><button class="btn sm" onclick={() => allow(t)}>Remove</button></div>
    {/each}
    {#if open}
      <PackageForm button="Block" add={deny} close={() => (open = false)} />
    {:else}
      <div class="row"><span class="m"><b>{denied.length ? 'Block another package' : 'Block a package'}</b><small>It stays blocked even if you trust its publisher or pause the wait</small></span><button class="btn sm" onclick={() => (open = true)}>Add…</button></div>
    {/if}
  </div>
</section>
