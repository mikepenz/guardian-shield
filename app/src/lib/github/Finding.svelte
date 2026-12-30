<script lang="ts">
  import { call, type RepoFinding } from '../api';
  import Code from '../Code.svelte';
  import Icon from '../Icon.svelte';
  import SendToClaude from '../SendToClaude.svelte';
  import { prompt } from './prompt';
  import { unfold } from '../motion';
  import { copy, fail } from '../state.svelte';

  let { finding: f, repository }: { finding: RepoFinding; repository: string } = $props();
  const uid = $props.id();
  /** There is something to do or to read besides the one line. */
  const more = $derived(f.state !== 'good');
  let chosen = $state<boolean | null>(null);
  const open = $derived(more && (chosen ?? f.state === 'bad'));
  const LOOK = { good: ['check', 'ok', 'Good'], weak: ['warn', 'held', 'Could be safer'], bad: ['stop', 'bad', 'Not safe'], unknown: ['unknown', 'dim', 'Not checked'] } as const;
  const look = $derived(LOOK[f.state] ?? LOOK.unknown);
</script>

<article class="finding" class:open aria-labelledby={uid}>
  <span class="mark {look[1]}"><Icon name={look[0]} size={18} /></span>
  <div class="body">
    <header>
      <h4 id={uid}>{#if more}<button class="fold" aria-expanded={open} onclick={() => (chosen = !open)}>{f.title}</button>{:else}{f.title}{/if}</h4>
      {#if f.state === 'good'}<span class="vh">{look[2]}</span>{:else}<span class="st {look[1]}">{f.manual ? 'By hand' : look[2]}</span>{/if}
      {#if more}<span class="turn"><Icon name="chev" size={15} tone="dim" /></span>{/if}
    </header>
    <p class="found">{f.text}</p>
    {#if open}
      <div class="reveal" transition:unfold>
        {#if f.details.length}<ul>{#each f.details as line}<li>{line}</li>{/each}</ul>{/if}
        <h5>Why it matters</h5>
        <p>{f.why}</p>
        {#if f.fix}<h5>What to do</h5><p>{f.fix}</p>{/if}
        {#if f.command}<div class="command"><Code text={f.command} /></div>{/if}
        <div class="acts">
          {#if f.command}<button class="btn sm" onclick={() => copy(f.command, 'Command').catch(fail)}><Icon name="copy" size={14} />Copy command</button>{/if}
          <button class="btn sm" onclick={() => call('open_link', { url: f.link }).catch(fail)}><Icon name="open" size={14} />Open on GitHub</button>
          {#if !f.manual && (f.state === 'bad' || f.state === 'weak')}<SendToClaude small {repository} prompt={() => prompt(repository, f)} />{/if}
        </div>
      </div>
    {/if}
  </div>
</article>

<style>
  .finding { position: relative; display: flex; gap: 12px; padding: 12px 16px; overflow-wrap: anywhere; }
  .mark { display: flex; height: 20px; align-items: center; }
  .mark.ok { color: var(--ok); } .mark.held { color: var(--warn); } .mark.bad { color: var(--bad); } .mark.dim { color: var(--text-3); }
  .body { flex: 1; min-width: 0; max-width: 72ch; }
  header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px 12px; }
  .st { margin-left: auto; }
  .turn { display: flex; transition: rotate 160ms; }
  .open .turn { rotate: 90deg; }
  h4 { margin: 0; font-size: 14px; font-weight: 500; }
  .open h4 { font-weight: 600; }
  .fold { padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: left; }
  /* The whole closed row can be pressed. Once open, only its top, so that text can be selected. */
  .fold::after { content: ''; position: absolute; inset: 0; }
  .open .fold::after { bottom: auto; height: 44px; }
  .finding:not(.open):has(.fold):hover { background: var(--hover); }
  .fold:focus-visible { outline: none; }
  .fold:focus-visible::after { outline: 2px solid var(--accent); outline-offset: -2px; }
  p { margin: 2px 0 0; text-wrap: pretty; }
  .found { color: var(--text-3); font-size: 12.5px; }
  .open .found { margin-top: 4px; color: var(--text); font-size: 14px; }
  h5 { margin: 14px 0 0; color: var(--text-3); font-size: 12.5px; font-weight: 500; }
  ul { display: grid; gap: 3px; margin: 8px 0 0; padding: 0; list-style: none; color: var(--text-2); font: 12.5px/1.5 var(--mono); }
  .command { margin-top: 10px; }
  .acts { margin-top: 10px; }
</style>
