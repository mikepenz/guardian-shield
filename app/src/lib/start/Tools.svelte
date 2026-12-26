<script module lang="ts">
  import type { Step } from './step';
  export const step: Step = { id: 'tools', name: 'Your tools', done: (s) => s.installed && s.tools.every((t) => t.state === 'ready'), later: true };
</script>

<script lang="ts">
  import { call, explain } from '../api';
  import Icon from '../Icon.svelte';
  import { served } from '../mode/mode';
  import { app, toast } from '../state.svelte';
  import { attempt } from './attempt.svelte';
  import { connect } from './connect';
  import Page from './Page.svelte';
  import type { Props } from './step';
  import ToolList from './ToolList.svelte';

  let { s, next, later }: Props = $props();
  const a = attempt();
  const change = $derived(s.tools.filter((t) => t.state === 'change'));
  const apply = (only?: string) => a.run(async () => { await call('setup_apply', { only }); toast(only ? `${only} is connected` : 'Your tools are connected'); });
  const one = (t: Props['s']['tools'][number]) => a.busy || connect([t], () => apply(t.name));
</script>

<Page title="Connect your tools" lead="Each needs a few lines so it {served(s) ? 'asks the server on this Mac' : 'accepts the certificate'}. You see every line before anything changes.{!served(s) && app.data?.lanes.some((l) => l.id === 'cargo') ? ' Cargo needs none.' : ''}" later={change.length ? later : undefined}>
  <div class="list"><ToolList tools={s.tools} pick={one} /></div>
  {#if s.tools.some((t) => t.state !== 'ready')}<p class="fine">While protection is on, a tool that isn’t connected can’t download packages.</p>{/if}
  <div role="status">{#if a.error && !a.busy}<div class="callout held"><Icon name="warn" /><span>The files couldn’t be changed: {explain(a.error)}. Check that you may write to them, then try again.</span></div>{/if}</div>
  {#snippet actions()}
    {#if change.length}<button class="btn primary" data-go aria-disabled={a.busy} onclick={() => a.busy || connect(s.tools, () => apply())}>Show changes</button>
    {:else}<button class="btn primary" data-go onclick={next}>Continue</button>{/if}
  {/snippet}
</Page>

<style>
  .list { margin-top: 22px; }
  .fine { margin-top: 12px; color: var(--text-3); font-size: 12.5px; }
</style>
