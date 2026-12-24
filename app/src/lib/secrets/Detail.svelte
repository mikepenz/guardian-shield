<script lang="ts">
  import type { Secret, Vault } from '../api';
  import Icon from '../Icon.svelte';
  import Level from '../Level.svelte';
  import Seg from '../Seg.svelte';
  import { copy, fail } from '../state.svelte';
  import { home } from '../text';
  import { row, start } from './list';
  import Steps from './Steps.svelte';

  // `gone` is one that the last look did not find any more. Its last step, replacing it, still counts.
  let { secret, gone, vault, pick, hide, done }: { secret: Secret; gone: boolean; vault: Vault; pick: (v: Vault) => void; hide: () => void; done: () => void } = $props();
  const uid = $props.id();
  const f = $derived(secret.finding);
</script>

<article aria-labelledby={uid}>
  <h2 id={uid}>{row(f).name}</h2>
  <p class="lead">{home(f.file)}, line {f.line}</p>
  <div class="acts meta">{#if !gone}<Level level={f.severity} />{/if}<button class="btn sm" onclick={() => copy(f.file, 'Path').catch(fail)}><Icon name="copy" size={14} />Copy path</button></div>
  {#if gone}
    <div class="callout held"><Icon name="warn" /><span><b>Not found at the last look.</b> If you moved it, do the last step too: the old secret has to be replaced.</span></div>
  {/if}
  <dl class="facts">
    {#if row(f).name !== f.title}<dt>What it is</dt><dd>{f.title}</dd>{/if}
    <dt>Key</dt><dd><code>{f.key}</code></dd>
    {#if start(f)}<dt>Starts with</dt><dd><code>{start(f)}</code></dd>{/if}
  </dl>
  <header><h3>Move it out of the file</h3><Seg label="Password manager" value={vault} options={[['onepassword', '1Password'], ['protonpass', 'Proton Pass']]} {pick} /></header>
  <Steps steps={secret.plan[vault]} />
  <div class="more">
    {#if gone}
      <span class="m"><small>Replaced it, or nothing to replace?</small></span><button class="btn sm" onclick={done}><Icon name="check" size={14} />Remove from the list</button>
    {:else}
      <span class="m"><small>A test key or a made-up value?</small></span><button class="btn sm" onclick={hide}>This is not a secret</button>
    {/if}
  </div>
</article>

<style>
  article { min-width: 0; }
  .lead { overflow-wrap: anywhere; }
  .meta { align-items: center; margin-top: 12px; }
  .facts { grid-template-columns: 96px minmax(0, 1fr); margin: 16px 0 24px; }
  dd { overflow-wrap: anywhere; }
  header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 16px; margin-bottom: 16px; }
  .more { flex-wrap: wrap; margin-top: 4px; }
</style>
