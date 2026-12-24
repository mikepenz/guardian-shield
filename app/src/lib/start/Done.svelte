<script module lang="ts">
  import type { Step } from './step';
  export const step: Step = { id: 'done', name: 'Done', done: () => false };
</script>

<script lang="ts">
  import Icon from '../Icon.svelte';
  import Import from '../Import.svelte';
  import Page from './Page.svelte';
  import type { Props } from './step';

  let { s, next }: Props = $props();
  const open = $derived(s.tools.filter((t) => t.state !== 'ready').map((t) => t.name));
</script>

<Page title="You’re protected." lead="Every new download from a package registry is checked from now on.">
  {#if open.length}<div class="callout held"><Icon name="warn" /><span><b>Not connected yet: {open.join(', ')}.</b> Their downloads fail until you connect them, under Settings, Manage.</span></div>
  {:else if s.tools.length}<div class="callout"><Icon name="agents" /><span>Open a new terminal, so your tools pick up the change.</span></div>{/if}
  <section>
    <h3>Your projects</h3>
    <p>Choose where they are, to hear about known problems in them. It runs in the background, and again every 6 hours.</p>
    <Import />
  </section>
  <section>
    <h3>New versions wait 7 days</h3>
    <p>Most malware is found within that time. If you need one sooner, you can allow just that version.</p>
  </section>
  <section>
    <h3>What a block looks like</h3>
    <figure class="card">
      <div class="row"><Icon name="stop" size={22} tone="bad" /><span class="m"><b>example-logger 1.0.4 was blocked</b><small>It is known malware. my-project asked for it.</small></span></div>
      <figcaption>An example. The install fails, and nothing from it reaches your Mac.</figcaption>
    </figure>
  </section>
  {#snippet actions()}<button class="btn primary" data-go onclick={next}>Show overview</button>{/snippet}
</Page>

<style>
  section { margin-top: 24px; } section p { margin: 3px 0 10px; color: var(--text-2); }
  figure { margin: 8px 0 0; }
  figcaption { padding: 8px 16px; border-top: 1px solid var(--line); color: var(--text-3); font-size: 12.5px; }
  .callout { margin: 20px 0 0; }
</style>
