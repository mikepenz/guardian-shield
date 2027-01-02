<script lang="ts">
  import { ask, type Details } from './api';
  import Compared from './details/Compared.svelte';
  import Installed from './details/Installed.svelte';
  import { counting } from './details/marks';
  import Moved from './details/Moved.svelte';
  import Reports from './details/Reports.svelte';
  import Uses from './details/Uses.svelte';
  import Verdict from './details/Verdict.svelte';
  import Icon from './Icon.svelte';
  import SendToClaude from './SendToClaude.svelte';
  import { app, copy, deny, fail, link } from './state.svelte';
  import { folder, pluginId } from './text';

  let d = $state<Details | null>(null);
  let box: HTMLElement | undefined = $state();
  let scroller: HTMLElement | undefined = $state();
  let scrolled = $state(false);
  const before = document.activeElement as HTMLElement | null;
  let reports = $state<Reports>(), moved = $state<Moved>();
  // The panel is made new for every package, so what was asked for is there before the answer, and stays while it leaves.
  const { ecosystem, package: asked, version, project = '', advisory = '' } = app.details!;
  /** The reports that count in the project the panel was opened from. */
  const open = $derived(d ? counting(d, project) : []);
  // The group of a Maven name, or the scope of an npm one, is set smaller than the name itself.
  const plugin = pluginId(asked);
  const [, group, name] = (plugin ? `${plugin}` : asked).match(/^(.*[:/])([^:/]+)$/) ?? ['', '', plugin ?? asked];
  const close = () => (app.details = null);
  $effect(() => {
    void app.version;
    if (!app.details) return;
    let current = true;
    void ask<Details>('details', { ecosystem, package: asked, version }).then((a) => { if (current) d = a; }).catch((e) => { fail(e); close(); });
    return () => { current = false; };
  });
  // The part that scrolls has the focus, so arrow keys move it.
  $effect(() => {
    scroller?.focus();
    return () => {
      if (before?.isConnected) before.focus();
      // What opened the panel is gone, and nothing else took the focus.
      else if (document.activeElement === document.body) document.querySelector<HTMLElement>('.main button.row, .main input')?.focus();
    };
  });
  /** A group of radio buttons is one stop, as it is everywhere else. */
  const stop = (e: HTMLElement) => !(e instanceof HTMLInputElement && e.type === 'radio') || e === (box!.querySelector(`input[name="${e.name}"]:checked`) ?? box!.querySelector(`input[name="${e.name}"]`));
  function key(e: KeyboardEvent) {
    if (app.sheet) return;
    if (e.key === 'Escape' && !moved?.dismiss() && !reports?.dismiss()) close();
    if (e.key !== 'Tab' || !box) return;
    const all = [...box.querySelectorAll<HTMLElement>('button:not(:disabled), input')].filter(stop), active = document.activeElement!;
    let to = all.indexOf(active as HTMLElement) + (e.shiftKey ? -1 : 1);
    // From a place that is no stop, such as the report that was chosen, go on from there.
    if (!all.includes(active as HTMLElement)) {
      const after = all.findIndex((a) => active.compareDocumentPosition(a) & Node.DOCUMENT_POSITION_FOLLOWING);
      to = (after < 0 ? all.length : after) - (e.shiftKey ? 1 : 0);
    }
    e.preventDefault();
    all[(to + all.length) % all.length]?.focus();
  }
  /** The one project that the package is in, where Claude Code can start. */
  const only = (d: Details) => {
    // Only a folder can be opened. An editor is named, not a folder.
    const all = (project ? [project] : [...new Set(d.uses.map((u) => u.project))]).filter((p) => p.startsWith('/'));
    return all.length === 1 ? all[0]! : undefined;
  };
  /** Said here and to the agent that is asked to fix it, while one of the open reports is about malware. */
  const warning = $derived(open.some((r) => r.malware) ? app.data?.revoke_warning : null);
  const prompt = (d: Details) => {
    const where = project ? [project] : d.uses.map((u) => u.project).filter(Boolean);
    const found = open.map((r) => `- ${r.id} (${r.severity}): ${r.summary || 'malware'}`).join('\n');
    if (d.add_on) return `Look into the ${d.add_on.noun} ${d.package} ${d.version} (${d.ecosystem})${where.length ? `, installed in ${[...new Set(where)].join(', ')}` : ''}. Guardian Shield found:\n${found}\nCheck with \`guardian extensions\` where it is installed, and tell me how to remove or replace it. Do not uninstall, delete or change anything before I agree.${warning ? ` ${warning}` : ''}`;
    return `Fix the known problems of ${d.package} ${d.version} (${d.ecosystem}). ${where.length ? `It is used in:\n${where.map((p) => `- ${p}`).join('\n')}\n` : ''}Guardian Shield found:\n${found}\n${d.update_to ? `${d.update_to} is the lowest version without them.` : open.every((r) => r.fixed_in) && open.length < d.reports.length ? `They are fixed in: ${[...new Set(open.map((r) => r.fixed_in))].join(', ')}.` : 'No version without them is known, so look for a replacement.'} Find out what requires it, update that, and run the tests. If a version is refused because it is too new, do not try to get around that.${warning ? ` ${warning}` : ''}`;
  };
</script>

<svelte:window onkeydown={key} />
<div class="layer side-layer clear-view">
  <button class="behind" tabindex="-1" aria-label="Close" onclick={close}></button>
  <div class="drawer glass frost" role="dialog" aria-modal="true" aria-labelledby="details" tabindex="-1" bind:this={box}>
    <header class:over={scrolled}>
      <div>
        <p class="eco">{d?.name ?? ''}{#if plugin}<span class="pill">plugin</span>{/if}</p>
        <h2 id="details">{#if group}<span class="ns">{group}</span><wbr />{/if}{name}</h2>{#if plugin}<p class="coord"><code class="chipcode" title="The whole name">{asked}</code><button class="btn sm" onclick={() => copy(asked, 'Name')}><Icon name="copy" size={14} />Copy</button></p>{/if}
      </div>
      <button class="icon" aria-label="Close" onclick={close}><Icon name="close" size={16} /></button>
    </header>
    <div class="scroll" tabindex="-1" bind:this={scroller} onscroll={() => (scrolled = scroller!.scrollTop > 0)}>
      {#if d}
        {#if d.moved}<Moved bind:this={moved} {d} />{/if}
        <!-- A clean verdict below a warning would read as all clear. -->
        {#if d.check && !d.reports.length}<Compared {d} />{:else if !d.moved?.open || d.reports.length}<Verdict {d} {open} where={folder(project)} />{/if}
        {#if warning}<div class="callout bad"><Icon name="stop" /><span>{warning}</span></div>{/if}
        {#if d.add_on}<p class="after">Editors download {d.add_on.noun}s on their own, not through Guardian Shield. It is only looked at afterwards, so it is never blocked, and nothing is removed for you.{open.length ? ` ${d.add_on.remove}` : ''}</p>
        {:else if d.outside && !d.check}<p class="after">This comes from its Git server, not through Guardian Shield. It is only looked at afterwards, in lockfiles, so it is never blocked or made to wait.</p>{/if}
        {#if d.ecosystem === 'composer'}<p class="after">Versions that may not be used are kept out of composer update and require. An install from a composer.lock that already names one isn’t held back.</p>{/if}
        <div class="actions">
          {#if d.version && open.length}
            <button class="btn primary main-act" onclick={() => copy(prompt(d!), 'Prompt')}><Icon name="copy" size={15} />Copy prompt for an agent</button>
            <SendToClaude prompt={() => prompt(d!)} folder={only(d!)} />
          {/if}
          <button class="btn" onclick={() => link(d!.page)}><Icon name="open" size={14} />{d.add_on ? `${d.add_on.noun[0]!.toUpperCase()}${d.add_on.noun.slice(1)}` : 'Package'} page</button>
          {#if !d.outside}<button class="btn" onclick={() => deny(d!.ecosystem, d!.package)}><Icon name="stop" size={14} />Never allow</button>{/if}
        </div>
        {#if d.add_on}<Installed {d} />
        {:else}<Uses uses={d.uses} versions={!d.version} now={app.data?.now ?? Math.floor(Date.now() / 1000)} />{/if}
        {#if d.reports.length}<Reports bind:this={reports} {d} {project} {advisory} />{/if}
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
  .after { margin-top: 10px; color: var(--text-2); font-size: 13px; text-wrap: pretty; }
  .scroll :global(section + section) { margin-top: 16px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 16px; }
  .actions .btn { min-height: 36px; }
  .main-act { flex: 1; }
  .scroll :global(.sec) { margin: 18px 0 0; padding-top: 16px; border-top: 1px solid color-mix(in srgb, var(--text) 12%, transparent); }
</style>
