<script lang="ts">
  import { ask, type Details } from './api';
  import Icon from './Icon.svelte';
  import Project from './Project.svelte';
  import { app, copy, fail, link } from './state.svelte';
  import { moment, tone } from './text';

  let d = $state<Details | null>(null);
  let box: HTMLElement | undefined = $state();
  const before = document.activeElement as HTMLElement | null;
  const close = () => (app.details = null);
  $effect(() => {
    void app.version;
    if (!app.details) return;
    let current = true;
    void ask<Details>('details', { ...app.details }).then((a) => { if (current) d = a; }).catch((e) => { fail(e); close(); });
    return () => { current = false; };
  });
  $effect(() => { box?.focus(); return () => before?.focus(); });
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
<div class="layer side-layer">
  <button class="behind" tabindex="-1" aria-label="Close" onclick={close}></button>
  <div class="drawer glass" role="dialog" aria-modal="true" aria-labelledby="details" tabindex="-1" bind:this={box}>
    {#if d}
      <header>
        <div><p class="tag">{d.name}</p><h2 id="details">{d.package}</h2>{#if d.version}<p class="lead">Version {d.version}</p>{/if}</div>
        <button class="icon" aria-label="Close" onclick={close}><Icon name="close" size={16} /></button>
      </header>
      <div class="acts"><button class="btn sm" onclick={() => link(d!.page)}><Icon name="open" size={14} />Package page</button>
        {#if d.version && d.reports.length}<button class="btn sm" onclick={() => copy(prompt(d!), 'Prompt')}><Icon name="copy" size={14} />Copy prompt for an agent</button>{/if}</div>
      {#if d.version}
        {#if d.reports.some((r) => r.malware)}<div class="callout bad"><Icon name="stop" /><span>This is known malware. Remove it, and replace every password and key it could read.</span></div>
        {:else if d.update_to}<div class="callout ok"><Icon name="shieldok" /><span>Update to <b>{d.update_to}</b> or later. That fixes {d.reports.length === 1 ? 'this problem' : `all ${d.reports.length} problems`}.</span></div>
        {:else if d.reports.length}<div class="callout held"><Icon name="warn" /><span>No version without {d.reports.length === 1 ? 'this problem' : 'these problems'} is known yet.</span></div>
        {:else}<div class="callout ok"><Icon name="shieldok" /><span>No known problems.</span></div>{/if}
      {/if}
      {#if d.reports.length}
        <section class="sec"><header><h3>{d.version ? 'Known problems' : 'All reports'}</h3></header>
          {#each d.reports as r (r.id)}
            <div class="report">
              <div class="line"><span class="st {tone(r)}">{r.malware ? 'Malware' : r.severity === 'Unknown' ? 'Not rated' : r.severity}</span><span class="tag">{[r.id, ...r.cves].join(', ')}</span></div>
              <p>{r.malware ? 'This package was published to harm whoever installs it.' : r.summary || 'The report has no short description.'}</p>
              <div class="line"><button class="link" onclick={() => link(r.url)}>Read the report<Icon name="open" size={13} /></button>{#if d.version}<span class="tag">{r.fixed_in ? `Fixed in ${r.fixed_in}` : 'No fix yet'}</span>{/if}</div>
            </div>
          {/each}
        </section>
      {/if}
      <section class="sec"><header><h3>Used by</h3></header>
        {#each d.uses as u}
          <div class="use">{#if u.project}<Project path={u.project} />{:else}<span class="tag">No project known</span>{/if}<small class="tag">{d.version ? '' : `${u.version}, `}last downloaded {moment(u.last, app.data?.now ?? u.last)}</small></div>
        {:else}<p class="tag">Nothing on this Mac downloaded it through Guardian Shield.</p>{/each}
      </section>
    {/if}
  </div>
</div>
