<script lang="ts">
  import Icon from './Icon.svelte';
  import { app, copy, fail } from './state.svelte';
  let typed = $state('');
  let days = $state(app.sheet?.days ?? 0);
  let box: HTMLDivElement | undefined = $state();
  const s = $derived(app.sheet);
  const before = document.activeElement as HTMLElement | null;
  $effect(() => { (box?.querySelector('input') ?? box)?.focus(); return () => before?.focus(); });
  const close = () => (app.sheet = null);
  const go = () => { const done = s!.done; close(); void done(days); };
  const ready = $derived(!s?.word || typed.trim().toLowerCase() === s.word);
  const fits = $derived(s?.days === undefined || (Number.isInteger(days) && days >= 1 && days <= 90));
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') close();
    if (e.key !== 'Tab' || !box) return;
    const all = [...box.querySelectorAll<HTMLElement>('button:not(:disabled), input')], at = all.indexOf(document.activeElement as HTMLElement);
    e.preventDefault();
    all[(at + (e.shiftKey ? -1 : 1) + all.length) % all.length]?.focus();
  }
</script>

<svelte:window onkeydown={key} />
{#if s}
  <div class="layer">
    <div class="sheet glass" role="dialog" aria-modal="true" aria-labelledby="sheet" tabindex="-1" bind:this={box}>
      <h2 id="sheet">{s.title}</h2>
      <p>{s.text}</p>
      {#each s.lines ?? [] as l}<div class="diff" style="margin-bottom:10px"><header>{l.file}</header>{#each l.remove ?? [] as r}<div class="d">− {r}</div>{/each}{#each l.add as a}<div class="a">+ {a}</div>{/each}</div>{/each}
      {#if s.steps}<ol class="steps">{#each s.steps as step}<li>{step}</li>{/each}</ol>{/if}
      {#each s.ways ?? [] as w (w.tool)}
        <div class="diff way">
          <header><span>{w.file ? `${w.tool}: add this to ${w.file}` : w.tool}</span><button class="btn sm" aria-label="Copy for {w.tool}" onclick={() => copy(w.code, w.file ? 'Lines' : 'Command').catch((e) => fail(e))}><Icon name="copy" size={14} />Copy</button></header>
          <div>{w.code}</div>
        </div>
        {#if w.note}<p class="note">{w.note}</p>{/if}
      {/each}
      {#if s.code}<code class="code">{s.code}</code>{/if}
      {#if s.days !== undefined}<label class="confirm"><span>Days, from 1 to 90</span><input type="number" min="1" max="90" bind:value={days} onkeydown={(e) => e.key === 'Enter' && fits && go()} /></label>{/if}
      {#if s.word}<label class="confirm"><span>Type <b>{s.word}</b> to continue</span><input autocomplete="off" spellcheck="false" bind:value={typed} onkeydown={(e) => e.key === 'Enter' && ready && go()} /></label>{/if}
      <div class="acts">{#if s.cancel !== ''}<button class="btn ghost" onclick={close}>{s.cancel ?? 'Cancel'}</button>{/if}<button class="btn {s.bad ? 'danger' : 'primary'}" disabled={!ready || !fits} onclick={go}>{s.button}</button></div>
    </div>
  </div>
{/if}

<style>
  .way header { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .note { margin: 6px 0 12px; color: var(--text-3); font-size: 12.5px; }
</style>
