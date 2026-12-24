<script lang="ts">
  import { ask, type Details } from './api';
  import Reports from './details/Reports.svelte';
  import Uses from './details/Uses.svelte';
  import Verdict from './details/Verdict.svelte';
  import Icon from './Icon.svelte';
  import { app, copy, fail, link } from './state.svelte';

  let d = $state<Details | null>(null);
  let box: HTMLElement | undefined = $state();
  let scroller: HTMLElement | undefined = $state();
  let scrolled = $state(false);
  const before = document.activeElement as HTMLElement | null;
  // The panel is made new for every package, so the name is there before the answer.
  const asked = app.details!.package;
  // The group of a Maven name, or the scope of an npm one, is set smaller than the name itself.
  const [, group, name] = asked.match(/^(.*[:/])([^:/]+)$/) ?? ['', '', asked];
  const close = () => (app.details = null);
  $effect(() => {
    void app.version;
    if (!app.details) return;
    let current = true;
    void ask<Details>('details', { ...app.details }).then((a) => { if (current) d = a; }).catch((e) => { fail(e); close(); });
    return () => { current = false; };
  });
  // The part that scrolls has the focus, so arrow keys move it.
  $effect(() => { scroller?.focus(); return () => before?.focus(); });
  function key(e: KeyboardEvent) {
    if (app.sheet) return;
    if (e.key === 'Escape') close();
    if (e.key !== 'Tab' || !box) return;
    const all = [...box.querySelectorAll<HTMLElement>('button')], at = all.indexOf(document.activeElement as HTMLElement);
    e.preventDefault();
    all[(at + (e.shiftKey ? -1 : 1) + all.length) % all.length]?.focus();
  }
  const prompt = (d: Details) => `Fix the known problems of ${d.package} ${d.version} (${d.ecosystem}). ${d.uses.length ? `It is used in:\n${d.uses.filter((u) => u.project).map((u) => `- ${u.project}`).join('\n')}\n` : ''}Guardian Shield found:\n${d.reports.map((r) => `- ${r.id} (${r.severity}): ${r.summary || 'malware'}`).join('\n')}\n${d.update_to ? `${d.update_to} is the lowest version without them.` : 'No version without them is known, so look for a replacement.'} Find out what requires it, update that, and run the tests. If a version is refused because it is too new, do not try to get around that.`;
</script>

<svelte:window onkeydown={key} />
<div class="layer side-layer clear-view">
  <button class="behind" tabindex="-1" aria-label="Close" onclick={close}></button>
  <div class="drawer glass frost" role="dialog" aria-modal="true" aria-labelledby="details" tabindex="-1" bind:this={box}>
    <header class:over={scrolled}>
      <div>
        <p class="eco">{d?.name ?? ''}</p>
        <h2 id="details">{#if group}<span class="ns">{group}</span><wbr />{/if}{name}</h2>
      </div>
      <button class="icon" aria-label="Close" onclick={close}><Icon name="close" size={16} /></button>
    </header>
    <div class="scroll" tabindex="-1" bind:this={scroller} onscroll={() => (scrolled = scroller!.scrollTop > 0)}>
      {#if d}
        <Verdict {d} />
        <div class="actions">
          {#if d.version && d.reports.length}
            <button class="btn primary main-act" onclick={() => copy(prompt(d!), 'Prompt')}><Icon name="copy" size={15} />Copy prompt for an agent</button>
          {/if}
          <button class="btn" onclick={() => link(d!.page)}><Icon name="open" size={14} />Package page</button>
        </div>
        <Uses uses={d.uses} versions={!d.version} now={app.data?.now ?? Math.floor(Date.now() / 1000)} />
        {#if d.reports.length}<Reports {d} />{/if}
      {/if}
    </div>
  </div>
</div>

<style>
  /* Little dimming and no blur of its own: a blur here would also keep the panel from seeing the page. */
  .side-layer.clear-view { grid-template-rows: minmax(0, 1fr); background: rgb(18 18 20 / .12); -webkit-backdrop-filter: none; backdrop-filter: none; }
  /* As tall as what it says, so no empty glass covers the list. */
  .drawer.frost { display: flex; flex-direction: column; align-self: start; max-height: calc(100% - 16px); padding: 0; overflow: hidden; border-radius: var(--r-l);
    background: color-mix(in srgb, var(--raised) 60%, transparent); -webkit-backdrop-filter: blur(20px) saturate(1.8); backdrop-filter: blur(20px) saturate(1.8);
    box-shadow: var(--float), inset 0 0 0 1px var(--edge), inset 0 1px 0 var(--edge); }
  @media (prefers-color-scheme: dark) {
    .side-layer.clear-view { background: rgb(0 0 0 / .22); }
    /* A little light in the tint, or dark glass on a dark page looks solid. The quietest text gets some too. */
    .drawer.frost { background: color-mix(in srgb, #303038 56%, transparent); --edge: rgb(255 255 255 / .13); --text-3: #a9a8b3; }
  }
  @media (prefers-reduced-transparency: reduce) {
    .drawer.frost { background: var(--raised); -webkit-backdrop-filter: none; backdrop-filter: none; }
  }
  .drawer.frost > header { flex: none; margin: 0; padding: 18px 16px 14px 20px; border-bottom: 1px solid transparent; }
  /* Says that something has moved up out of sight. */
  .drawer.frost > header.over { border-color: color-mix(in srgb, var(--text) 12%, transparent); }
  .eco { min-height: 18px; color: var(--text-2); font-size: 12.5px; }
  h2 { overflow-wrap: anywhere; }
  .ns { font: 500 16px var(--sans); color: var(--text-2); }
  .scroll { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 2px 20px 20px; }
  .scroll:focus { outline: 0; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 16px; }
  .actions .btn { min-height: 36px; }
  .main-act { flex: 1; }
  .scroll :global(.sec) { margin: 18px 0 0; padding-top: 16px; border-top: 1px solid color-mix(in srgb, var(--text) 12%, transparent); }
</style>
