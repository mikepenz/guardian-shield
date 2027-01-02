<script lang="ts">
  import type { Finding } from '../api';
  import Code from '../Code.svelte';
  import Icon from '../Icon.svelte';
  import SendToClaude from '../SendToClaude.svelte';
  import { call } from '../api';
  import { unfold } from '../motion';
  import { app, copy, fail, toast } from '../state.svelte';
  import { GUIDES } from './guides';
  import { prompt } from './prompt';

  /** `first` is open from the start, as is everything that is not safe. */
  let { finding: f, first = false, again }: { finding: Finding; first?: boolean; again: () => Promise<void> } = $props();
  const uid = $props.id();
  const issue = $derived(f.state === 'bad' || f.state === 'weak');
  let chosen = $state<boolean | null>(null);
  const open = $derived(issue && (chosen ?? (first || f.state === 'bad')));
  const guide = $derived(f.fix ? GUIDES[f.id] : undefined);
  const LOOK = { good: ['check', 'ok', 'Good'], weak: ['warn', 'held', 'Could be safer'], bad: ['stop', 'bad', 'Not safe'], unknown: ['unknown', 'dim', 'Not checked'] } as const;
  const look = $derived(LOOK[f.state] ?? LOOK.unknown);
  const put = (text: string, what: string) => copy(text, what).catch((e) => fail(e));

  let busy = $state(false);
  async function apply() {
    busy = true;
    try {
      const now = await call<Finding | null>('apply_fix', { id: f.id, shown: f.changes });
      if (now?.state === 'good') toast(`Fixed and checked again. ${now.text}`, 6000);
      else fail(`The setting was changed, but the check is still not good: ${now?.text ?? 'there is no answer'}`);
    } catch (e) { fail(e); }
    await again();
    busy = false;
  }
  const show = () => (app.sheet = {
    title: `Fix “${f.title}”?`, button: 'Apply fix', done: apply,
    text: `Only this changes, and then it is checked again. Settings of single projects can still say something else.${f.caveat ? ` ${f.caveat}` : ''}${f.fix.includes('It needs') ? ` ${f.fix.slice(f.fix.indexOf('It needs'))}` : ''}`,
    lines: f.changes,
  });
</script>

<article class="finding" class:issue class:open aria-labelledby={uid}>
  <span class="mark {look[1]}"><Icon name={look[0]} size={18} /></span>
  <div class="body">
    <header>
      <h4 id={uid}>{#if issue}<button class="fold" aria-expanded={open} onclick={() => (chosen = !open)}>{f.title}</button>{:else}{f.title}{/if}</h4>
      {#if f.state === 'good'}<span class="vh">{look[2]}</span>{:else}<span class="st {look[1]}">{look[2]}</span>{/if}
      {#if issue}<span class="turn"><Icon name="chev" size={15} tone="dim" /></span>{/if}
    </header>
    <p class="found">{f.text}</p>
    {#if open}
      <div class="reveal" transition:unfold>
      <h5>Why it matters</h5>
      <p>{f.why}</p>
      {#if f.fix}
        <h5>What to do</h5>
        <p>{f.fix}</p>
        {#if f.caveat}<p class="note">{f.caveat}</p>{/if}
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
        {/if}
        <div class="acts">
          {#if !guide && f.pane}
            <button class="btn sm" onclick={() => call('open_pane', { id: f.id }).catch((e) => fail(e))}><Icon name="open" size={14} />Open System Settings</button>
          {:else if !guide}
            {#if f.changes?.length}<button class="btn sm primary" disabled={busy} aria-busy={busy} onclick={show}>{busy ? 'Applying…' : 'Apply fix…'}</button>{/if}<button class="btn sm" onclick={() => put(f.fix, 'Fix')}><Icon name="copy" size={14} />Copy fix</button>
          {/if}
          {#if issue}<SendToClaude small prompt={() => prompt(f, guide)} />{/if}
        </div>
      {/if}
      </div>
    {/if}
  </div>
</article>

<style>
  .finding { position: relative; display: flex; gap: 12px; padding: 12px 16px; overflow-wrap: anywhere; }
  .finding.open { padding: 16px 16px 18px; }
  .mark { display: flex; height: 20px; align-items: center; }
  .mark.ok { color: var(--ok); } .mark.held { color: var(--warn); } .mark.bad { color: var(--bad); } .mark.dim { color: var(--text-3); }
  .body { flex: 1; min-width: 0; max-width: 64ch; }
  header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px 12px; }
  .st { margin-left: auto; }
  .turn { display: flex; transition: rotate 160ms; }
  .open .turn { rotate: 90deg; }
  h4 { margin: 0; font-size: 14px; font-weight: 500; }
  .open h4 { font-weight: 600; }
  .fold { padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: left; }
  /* The whole closed card can be pressed. Once open, only its top, so that text can be selected. */
  .fold::after { content: ''; position: absolute; inset: 0; border-radius: var(--r-m); }
  .open .fold::after { bottom: auto; height: 44px; }
  .issue:not(.open):hover { background: var(--hover); }
  .fold:focus-visible { outline: none; }
  .fold:focus-visible::after { outline: 2px solid var(--accent); outline-offset: -2px; }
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
  .acts { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px; }
</style>
