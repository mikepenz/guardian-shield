<script lang="ts">
  import { call } from '../lib/api';
  import { failed, remedy, type Failed } from '../lib/failed';
  import Icon from '../lib/Icon.svelte';
  import { served, where as address } from '../lib/mode/mode';
  import { uninstall } from '../lib/uninstall/uninstall.svelte';
  import { connect } from '../lib/start/connect';
  import ToolList from '../lib/start/ToolList.svelte';
  import { act, app, copy, fail, go, inspect, openSettings, outdated, toast, turnOn } from '../lib/state.svelte';
  import { ago, folder, plural } from '../lib/text';

  const s = $derived(app.setup);
  /** Tools ask the server on this Mac, and macOS trusts nothing of ours. */
  const local = $derived(served(s));
  let busy = $state(false);
  $effect(() => { void app.version; void inspect(); });
  const failures = $derived(failed(app.data?.not_set_up ?? []));
  const change = $derived(s?.tools.filter((t) => t.state === 'change') ?? []);
  const connected = $derived(s?.tools.filter((t) => t.state === 'ready').map((t) => t.name) ?? []);
  const ready = $derived(!!s && s.service && s.trusted && s.extension === 'on' && !s.extension_old && !change.length);

  const where = (projects: string[]) => projects.length ? ` in ${folder(projects[0])}${projects.length > 1 ? ` and ${plural(projects.length - 1, 'other project', 'other projects')}` : ''}` : '';

  function help(f: Failed) {
    const r = remedy(f.tool);
    app.sheet = {
      title: `Fix downloads of ${f.tool}`, text: `${r.text} An entry goes away by itself once the program downloads.`, steps: r.steps, code: r.command,
      button: r.command ? 'Copy command' : 'Got it', cancel: r.command ? 'Close' : '', done: () => r.command && copy(r.command, 'Command'),
    };
  }
  const forget = (f?: Failed) => act(f ? `Dismissed. It shows again if ${f.tool} fails again.` : 'Cleared. A program shows again if it fails again.', 'forget-failed', { program: f ? f.program : null });

  async function run(name: string, done: string, args: Record<string, unknown> = {}) {
    busy = true;
    try { await call(name, args); toast(done); } catch (e) { fail(e); }
    busy = false;
    await inspect();
  }
  const disconnect = () => (app.sheet = {
    title: 'Disconnect your tools?', bad: true, button: 'Disconnect',
    text: `Only the lines that Guardian Shield added are removed from the files${s?.container ? ', with the container command for scripts' : ''}. As long as protection is on, these can’t download packages without them: ${connected.join(', ')}.`,
    done: () => run('setup_undo', 'Your tools are disconnected'),
  });
</script>

{#snippet step(done: boolean, title: string, text: string)}<Icon name={done ? 'check' : 'warn'} tone={done ? 'ok' : 'held'} /><span class="m"><b>{title}</b><small>{text}</small></span>{/snippet}

<div class="head"><div><h1>{ready ? failures.length ? 'Your tools are connected.' : 'Everything is connected.' : outdated() ? 'One more step.' : 'Let’s connect your Mac.'}</h1><p class="lead">{!ready && outdated() ? 'The app is new, but a part that runs outside of it is still the old version. Update it below.' : ready && failures.length ? local ? 'Some programs are not set to ask Guardian Shield, so their downloads failed.' : 'Some programs still didn’t accept the certificate, so their downloads failed.' : 'Guardian Shield checks every package before it reaches your Mac. You can undo all of this.'}</p></div></div>
{#if s}
  {#if failures.length}
    <section class="sec">
      <header><h3>Failed downloads</h3><span>Last 24 hours</span><button class="btn sm ghost" onclick={() => forget()}>Clear all</button></header>
      <div class="card">
        {#each failures as f (f.tool)}
          <div class="row">
            {@render step(false, `${f.tool}${where(f.projects)}, ${ago(f.at, app.data!.now)}`, `${remedy(f.tool).text} Refused for ${f.hosts.join(', ')}.`)}
            <button class="btn sm" onclick={() => help(f)}>How to fix</button>
            <button class="icon" title="Dismiss" aria-label="Dismiss {f.tool}" onclick={() => forget(f)}><Icon name="close" size={14} /></button>
          </div>
        {/each}
      </div>
    </section>
  {/if}
  <section class="sec">
    <header><h3>Protection</h3></header>
    <div class="card">
      <div class="row">
        {@render step(s.service && s.trusted, s.service && !s.trusted ? 'Trust the certificate' : s.service ? 'The background service runs' : s.installed ? 'Update the background service' : 'Install the background service', local ? `It serves ${address(s.address)} for your tools. macOS trusts no certificate of ours.` : 'It makes a certificate only for this Mac that works only for package registries, not for your bank or mail.')}
        {#if !s.service || !s.trusted}<button class="btn sm primary" disabled={busy} onclick={() => run('install_service', 'The service runs')}>{s.service ? 'Trust' : s.installed ? 'Update' : 'Install'}</button>{/if}
      </div>
      <div class="row">
        {@render step(s.extension === 'on' && !s.extension_old, s.extension_old ? 'Update the network extension' : s.extension === 'on' ? 'The network extension is on' : 'Turn on the network extension', 'It looks only at package registries. Everything else passes straight through.')}
        {#if s.extension !== 'on' || s.extension_old}<button class="btn sm" onclick={openSettings}>Open settings</button><button class="btn sm" disabled={!s.service || busy} class:primary={s.service} onclick={async () => { await turnOn(); await inspect(); }}>{s.extension_old ? 'Update' : 'Turn on'}</button>{/if}
      </div>
    </div>
  </section>
  {#if s.installed}
    <section class="sec">
      <header><h3>Your tools</h3>{#if !local && app.data?.lanes.some((l) => l.id === 'cargo')}<span>Cargo needs no change</span>{/if}</header>
      <ToolList tools={s.tools} pick={(t) => busy || connect([t], () => run('setup_apply', `${t.name} is connected. Open a new terminal for it.`, { only: t.name }))} />
    </section>
    <div class="acts sec" style="margin-top:-14px">
      {#if change.length}<button class="btn primary" disabled={busy} onclick={() => connect(s.tools, () => run('setup_apply', 'Your tools are connected. Open a new terminal for them.'))}>Show changes</button>{/if}
      {#if s.tools.some((t) => t.state === 'ready')}<button class="btn sm ghost" disabled={busy} onclick={disconnect}>Disconnect your tools…</button>{/if}
    </div>
  {/if}
  <section class="sec">
    <header><h3>In the terminal</h3></header>
    <div class="card"><div class="row">
      <span class="m"><b>The guardian command</b><small>{s.command ? 'Try guardian status' : 'Shows the state, explains blocks, and turns protection on and off'}</small></span>
      {#if s.command}<span class="st ok">Installed</span><button class="btn sm" disabled={busy} onclick={() => run('remove_command', 'The guardian command is removed')}>Remove</button>{:else}<button class="btn sm" disabled={!s.service || busy} onclick={() => run('install_command', 'Type guardian in a new terminal')}>Install</button>{/if}
    </div>
    {#if s.container !== null}
      <div class="row">
        <span class="m"><b>The container command for scripts</b><small>Containers that a script starts get the certificate too. It puts a command before Apple’s in new terminals. Apps you open from the Dock aren’t covered.</small></span>
        {#if s.container}<span class="st ok">Installed</span><button class="btn sm" disabled={busy} onclick={() => run('remove_container', 'The container command is removed. Open a new terminal.')}>Remove</button>{:else}<button class="btn sm" disabled={!s.service || busy} onclick={() => run('install_container', 'It works in new terminals and what they start')}>Install</button>{/if}
      </div>
    {/if}</div>
  </section>
  {#if !app.running && s.installed}<div class="acts sec"><button class="btn sm ghost" onclick={uninstall}>Remove Guardian Shield…</button></div>{/if}
  {#if ready}<button class="btn primary" onclick={() => go('overview')}>Show overview</button>{/if}
{/if}
