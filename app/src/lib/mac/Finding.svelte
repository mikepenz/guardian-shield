<script lang="ts">
  import type { Finding } from '../api';
  import Code from '../Code.svelte';
  import Icon from '../Icon.svelte';
  import { copy, fail } from '../state.svelte';
  import { GUIDES } from './guides';

  let { finding: f }: { finding: Finding } = $props();
  const uid = $props.id();
  const open = $derived(f.state === 'bad' || f.state === 'weak');
  const guide = $derived(f.fix ? GUIDES[f.id] : undefined);
  const LOOK = { good: ['check', 'ok', 'Good'], weak: ['warn', 'held', 'Could be safer'], bad: ['stop', 'bad', 'Not safe'], unknown: ['unknown', 'dim', 'Not checked'] } as const;
  const look = $derived(LOOK[f.state] ?? LOOK.unknown);
  const put = (text: string, what: string) => copy(text, what).catch((e) => fail(e));
</script>

<article class="finding" class:open aria-labelledby={uid}>
  <span class="mark {look[1]}"><Icon name={look[0]} size={18} /></span>
  <div class="body">
    <header>
      <h4 id={uid}>{f.title}</h4>
      {#if f.state === 'good'}<span class="vh">{look[2]}</span>{:else}<span class="st {look[1]}">{look[2]}</span>{/if}
    </header>
    <p class="found">{f.text}</p>
    {#if open}
      <h5>Why it matters</h5>
      <p>{f.why}</p>
      {#if f.fix}
        <h5>What to do</h5>
        <p>{f.fix}</p>
        {#if guide}
          <ol class="steps">
            {#each guide.steps as step}
              <li>
                <p>{step.text}</p>
                {#if step.code}
                  <div class="copyable"><Code text={step.code} /><button class="btn sm" aria-label="Copy {step.what}: {step.code}" onclick={() => put(step.code!, step.what === 'line' ? 'Line' : 'Command')}><Icon name="copy" size={14} />Copy {step.what}</button></div>
                {/if}
              </li>
            {/each}
          </ol>
          {#if guide.note}<p class="note">{guide.note}</p>{/if}
        {:else}
          <div class="acts"><button class="btn sm" onclick={() => put(f.fix, 'Fix')}><Icon name="copy" size={14} />Copy fix</button></div>
        {/if}
      {/if}
    {/if}
  </div>
</article>

<style>
  .finding { display: flex; gap: 12px; padding: 12px 16px; overflow-wrap: anywhere; }
  .finding.open { padding: 16px 16px 18px; }
  .mark { display: flex; height: 20px; align-items: center; }
  .mark.ok { color: var(--ok); } .mark.held { color: var(--warn); } .mark.bad { color: var(--bad); } .mark.dim { color: var(--text-3); }
  .body { flex: 1; min-width: 0; max-width: 64ch; }
  header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px 12px; }
  h4 { margin: 0; font-size: 14px; font-weight: 500; }
  .open h4 { font-weight: 600; }
  p { margin: 2px 0 0; text-wrap: pretty; }
  .found { color: var(--text-3); font-size: 12.5px; }
  .open .found { margin-top: 4px; color: var(--text); font-size: 14px; }
  h5 { margin: 14px 0 0; color: var(--text-3); font-size: 12.5px; font-weight: 500; }
  .steps { margin: 12px 0 0; padding: 0; }
  .steps li { padding: 0 0 12px 32px; }
  .steps li:last-child { padding-bottom: 0; }
  .copyable { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 6px; }
  /* A line to be typed exactly is not shown broken in two: the button moves below it instead. */
  .copyable :global(.code) { flex: 1 0 auto; max-width: 100%; margin: 0; }
  .note { margin-top: 12px; color: var(--text-3); font-size: 12.5px; }
  .acts { margin-top: 10px; }
</style>
