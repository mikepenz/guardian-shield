<script lang="ts">
  import { call, type Lane } from './lib/api';
  import Age from './lib/Age.svelte';
  import Icon from './lib/Icon.svelte';
  import { allow, app, asking, isOff, pause, putBlockedAway, start, stopped, turnOn, wait } from './lib/state.svelte';
  import { ago, clock, folder, plural } from './lib/text';

  start();
  const d = $derived(app.data);
  const first = $derived(asking()[0]);
  const bad = $derived(d?.blocked.find((b) => b.reason === 'malware' && d.now - b.at < 3600));
  const open = (screen: string) => call('open_screen', { screen });
  const total = $derived(d?.lanes.reduce((a, l) => a + l.bars.reduce((x, y) => x + y, 0), 0) ?? 0);
  const refused = $derived(stopped());
  const view = $derived(!app.running ? 'gone' : isOff() ? 'off' : bad ? 'bad' : refused ? 'stopped' : first ? 'held' : 'ok');
  const REFUSED: Record<string, string> = {
    vulnerable: 'has a critical known problem', insecure: 'was asked for without encryption', denied: 'is on your Never allow list',
    'bad-signature': 'doesn’t match what its registry signed',
  };
  /** Nothing left to ask, so the window goes. */
  async function keepWaiting() {
    const last = asking().length === 1;
    if (first && (await wait(first)) && last) await call('menu_close');
  }
  const paused = $derived(d?.status.paused_until);
  const online = $derived(d?.status.protection === 'on');
  const count = (l: Lane) => l.bars.reduce((a, b) => a + b, 0);
  // The busiest ones, in their usual order.
  const busy = $derived.by(() => {
    const top = [...(d?.lanes ?? [])].sort((a, b) => count(b) - count(a)).slice(0, 4);
    return (d?.lanes ?? []).filter((l) => top.includes(l) && count(l));
  });
  let height = $state(0);
  $effect(() => { if (height) void call('menu_size', { height }).catch(() => {}); });
</script>

{#snippet top(tone: string, icon: 'shieldok' | 'shield' | 'shieldpause' | 'shieldoff' | 'stop' | 'approvals', title: string, text: string)}
  <div class="top {tone}"><Icon name={icon} size={22} /><div><h2>{title}</h2><p>{text}</p></div></div>
{/snippet}
{#snippet lanes()}
  <div class="blk quad">{#each busy as l (l.id)}<div><b>{count(l).toLocaleString('en-US')}</b><small>{l.name}</small></div>{/each}</div>
{/snippet}

<div class="popover" role="dialog" aria-label="Guardian Shield" bind:offsetHeight={height}>
  {#if view === 'gone'}
    {@render top('bad', 'shieldoff', 'The service is not running', 'Package registries can’t be reached until it is.')}
    <div class="one"><button class="btn primary" onclick={() => open('setup')}>See what to do</button></div>
  {:else if d && view === 'off'}
    {@render top('bad', 'shieldoff', 'Protection is off', `${d.status.off ? 'You turned it off.' : 'The network extension is off.'} Packages now download unchecked.`)}
    <div class="one"><button class="btn primary" onclick={turnOn}>Turn on again</button></div>
  {:else if d && bad}
    {@render top('bad', 'stop', 'Malware was blocked', `${bad.package} ${bad.version} was stopped before it reached your Mac.${bad.project ? ` ${folder(bad.project)} asked for it.` : ''}`)}
    <div class="one"><button class="btn primary" onclick={() => open('approvals')}>See what to do</button></div>
    {@render lanes()}
  {:else if d && refused}
    {@render top('bad', 'stop', 'A download was blocked', `${refused.package} ${refused.version} ${REFUSED[refused.reason] ?? 'was refused'}.${refused.project ? ` ${folder(refused.project)} asked for it.` : ''}`)}
    <div class="one">
      {#if refused.reason === 'vulnerable'}
        <button class="btn primary" onclick={() => allow(refused, true, true)}>Allow once</button>
        <button class="btn" onclick={() => putBlockedAway(refused)}>Keep blocked</button>
      {:else}
        <button class="btn primary" onclick={() => open('approvals')}>See what to do</button>
        <button class="btn" onclick={() => putBlockedAway(refused)}>Dismiss</button>
      {/if}
    </div>
  {:else if d && first}
    {@render top('held', 'approvals', first.package, `${first.version} ${first.why === 'other-signer' ? 'is signed with a new key' : first.why ? 'isn’t signed' : first.published ? `came out ${ago(first.published, d.now)}` : 'has no known publish date'}.${first.projects[0] ? ` ${folder(first.projects[0])} asked for it.` : ''}`)}
    <div class="one">
      {#if first.published && !first.why}<Age published={first.published} />{/if}
      {#if first.note}<p class="key" style="margin:0 0 12px">An agent wrote: “{first.note}”</p>{/if}
      <button class="btn primary" onclick={() => allow(first, true)}>Allow this version</button>
      <button class="btn" onclick={keepWaiting}>Keep waiting{first.used ? `, use ${first.used}` : ''}</button>
    </div>
    {#if asking().length > 1}<div class="blk tag" style="font-size:13px">{asking().length - 1} more waiting after this</div>{/if}
  {:else if d}
    {@render top(paused || !online ? 'held' : '', paused ? 'shieldpause' : online ? 'shieldok' : 'shield', paused ? 'The wait is paused' : online ? 'You’re protected' : 'You’re offline', paused ? `Until ${clock(paused)}. Known malware is still blocked.` : `${plural(total, 'file')} checked in 24 hours. Nothing needs you.`)}
    {@render lanes()}
  {/if}
  <!-- Without this, a button that fails looks like one that does nothing. -->
  {#if app.toast}<div class="blk" role="status" style="font-size:13px">{app.toast}</div>{/if}
  <div class="foot">
    <button class="btn ghost sm" onclick={() => open('')}>Open Guardian Shield</button><span class="sp"></span>
    {#if d?.status.wait_days && (view === 'ok' || view === 'held' || view === 'bad' || view === 'stopped')}<button class="btn ghost sm" onclick={pause}><Icon name={paused ? 'play' : 'pause'} size={14} />{paused ? 'Resume' : 'Pause the wait'}</button>{/if}
  </div>
</div>
