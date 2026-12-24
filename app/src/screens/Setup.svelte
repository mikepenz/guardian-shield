<script lang="ts">
  import { call } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { app, fail, go, inspect, openSettings, outdated, toast, turnOn } from '../lib/state.svelte';
  import { home } from '../lib/text';

  const s = $derived(app.setup);
  let busy = $state(false);
  $effect(() => { void app.version; void inspect(); });
  const change = $derived(s?.tools.filter((t) => t.state === 'change') ?? []);
  const ready = $derived(!!s && s.service && s.trusted && s.extension === 'on' && !s.extension_old && !change.length);

  async function run(name: string, done: string) {
    busy = true;
    try { await call(name); toast(done); } catch (e) { fail(e); }
    busy = false;
    await inspect();
  }
  const disconnect = () => (app.sheet = {
    title: 'Disconnect your tools?', bad: true, button: 'Disconnect',
    text: 'Only the lines that Guardian Shield added are removed from the files. As long as protection is on, Gradle, Maven, Node and uv can’t download packages without them.',
    done: () => run('setup_undo', 'Your tools are disconnected'),
  });
  const connect = () => (app.sheet = {
    title: 'Change these files?', text: 'Only these lines are added, between two marks. Everything else in the files stays as it is, and the lines can be removed again.',
    lines: change.map((t) => ({ file: home(t.file), add: t.lines })), button: 'Change files', done: () => run('setup_apply', 'Your tools are connected. Open a new terminal for them.'),
  });
</script>

{#snippet step(done: boolean, title: string, text: string)}<Icon name={done ? 'check' : 'warn'} tone={done ? 'ok' : 'held'} /><span class="m"><b>{title}</b><small>{text}</small></span>{/snippet}

<div class="head"><div><h1>{ready ? 'Everything is connected.' : outdated() ? 'One more step.' : 'Let’s connect your Mac.'}</h1><p class="lead">{!ready && outdated() ? 'The app is new, but a part that runs outside of it is still the old version. Update it below.' : 'Guardian Shield checks every package before it reaches your Mac. You can undo all of this.'}</p></div></div>
{#if s}
  <section class="sec">
    <header><h3>Protection</h3></header>
    <div class="card">
      <div class="row">
        {@render step(s.service && s.trusted, s.service && !s.trusted ? 'Trust the certificate' : s.service ? 'The background service runs' : s.installed ? 'Update the background service' : 'Install the background service', 'It makes a certificate only for this Mac that works only for package registries, not for your bank or mail.')}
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
      <header><h3>Your tools</h3><span>Cargo needs no change</span></header>
      <div class="card">
        {#each s.tools as t (t.name)}
          <div class="row">{@render step(t.state === 'ready', t.name, t.state === 'conflict' ? t.why : home(t.file))}<span class="st {t.state === 'ready' ? 'ok' : 'held'}">{{ ready: 'Connected', change: 'Not connected', conflict: 'Needs you' }[t.state]}</span></div>
        {:else}<p class="empty">No tool on this Mac needs a change.</p>{/each}
      </div>
    </section>
    <div class="acts sec" style="margin-top:-14px">
      {#if change.length}<button class="btn primary" disabled={busy} onclick={connect}>Show changes</button>{/if}
      {#if s.tools.some((t) => t.state === 'ready')}<button class="btn sm ghost" disabled={busy} onclick={disconnect}>Disconnect your tools…</button>{/if}
    </div>
  {/if}
  <section class="sec">
    <header><h3>In the terminal</h3></header>
    <div class="card"><div class="row">
      <span class="m"><b>The guardian command</b><small>{s.command ? 'Try guardian status' : 'Shows the state, explains blocks, and turns protection on and off'}</small></span>
      {#if s.command}<span class="st ok">Installed</span><button class="btn sm" disabled={busy} onclick={() => run('remove_command', 'The guardian command is removed')}>Remove</button>{:else}<button class="btn sm" disabled={!s.service || busy} onclick={() => run('install_command', 'Type guardian in a new terminal')}>Install</button>{/if}
    </div></div>
  </section>
  {#if ready}<button class="btn primary" onclick={() => go('overview')}>Show overview</button>{/if}
{/if}
