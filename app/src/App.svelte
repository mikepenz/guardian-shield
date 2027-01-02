<script lang="ts">
  import { untrack } from 'svelte';
  import { on } from './lib/api';
  import Details from './lib/Details.svelte';
  import Icon from './lib/Icon.svelte';
  import type { ICONS } from './lib/icons';
  import { glide, linger, top } from './lib/motion';
  import NotificationReminder from './lib/NotificationReminder.svelte';
  import { watch } from './lib/notifications.svelte';
  import Sheet from './lib/Sheet.svelte';
  import { app, asking, go, isOff, outdated, pause, start, turnOn, update, type Screen } from './lib/state.svelte';
  import { clock } from './lib/text';
  import Agents from './screens/Agents.svelte';
  import Advisories from './screens/Advisories.svelte';
  import Alerts from './screens/Alerts.svelte';
  import News from './screens/News.svelte';
  import Approvals from './screens/Approvals.svelte';
  import GitHub from './screens/GitHub.svelte';
  import History from './screens/History.svelte';
  import Hit from './screens/Hit.svelte';
  import Overview from './screens/Overview.svelte';
  import Packages from './screens/Packages.svelte';
  import Projects from './screens/Projects.svelte';
  import Repositories from './screens/Repositories.svelte';
  import Secrets from './screens/Secrets.svelte';
  import Settings from './screens/Settings.svelte';
  import Setup from './screens/Setup.svelte';
  import Removed from './screens/Removed.svelte';
  import { removal } from './lib/uninstall/uninstall.svelte';
  import Start from './screens/Start.svelte';
  import { starting } from './lib/start/first.svelte';
  import Statistics from './screens/Statistics.svelte';
  import ThisMac from './screens/ThisMac.svelte';

  type Item = [Screen & keyof typeof ICONS, string];
  // What happens and what needs a person first, then what is about their code, then what is about the Mac.
  const NAV: [group: string, items: Item[]][] = [
    ['', [['overview', 'Overview'], ['news', 'News'], ['approvals', 'Approvals']]],
    ['Your code', [['projects', 'Projects'], ['packages', 'Packages'], ['advisories', 'Look up']]],
    ['This Mac', [['mac', 'This Mac'], ['hit', 'Am I hit?'], ['secrets', 'Secrets'], ['github', 'GitHub'], ['agents', 'Agents']]],
    ['More', [['statistics', 'Statistics']]],
  ];
  const SCREENS = { overview: Overview, news: News, alerts: Alerts, approvals: Approvals, packages: Packages, advisories: Advisories, projects: Projects, statistics: Statistics, mac: ThisMac, secrets: Secrets, github: GitHub, agents: Agents, settings: Settings, setup: Setup, history: History, repositories: Repositories, hit: Hit };
  const BELOW_SETTINGS: Screen[] = ['history', 'setup', 'repositories'];
  const open = (hash: string) => { const [screen, chosen] = hash.split(':'); if (screen in SCREENS) go(screen as Screen, chosen && decodeURIComponent(chosen)); };
  open(location.hash.slice(1));
  on('go', (screen) => open(String(screen)));
  start();
  watch();
  // Without the service there is nothing else to show, but for what does not ask it.
  const WITHOUT_SERVICE: Screen[] = ['setup', 'agents', 'github'];
  const screen = $derived(app.running || WITHOUT_SERVICE.includes(app.screen) ? app.screen : 'setup');
  const Current = $derived(SCREENS[screen]);
  // What the sidebar marks on a screen that is not in it.
  const above = $derived(BELOW_SETTINGS.includes(screen) ? 'settings' : screen === 'alerts' ? (app.chosen === 'news' ? 'news' : 'settings') : undefined);
  // A screen below another one (the history under Settings) is left by the way back, which finds the screen above as it was.
  let main: HTMLElement | undefined = $state();
  const left = new Map<Screen, number>();
  let was: Screen | undefined;
  let returned = $state(0);
  $effect.pre(() => {
    const now = screen;
    untrack(() => {
      const before = was;
      was = now;
      returned = 0;
      if (!before || before === now || !main) return;
      if (before === 'settings' && BELOW_SETTINGS.includes(now)) left.set('settings', main.scrollTop);
      else if (now === 'settings' && BELOW_SETTINGS.includes(before)) returned = left.get('settings') ?? 0;
    });
  });
  const paused = $derived(app.data?.status.paused_until);
  // The words stay while the toast fades, or an empty pill would be left.
  let said = $state('');
  $effect(() => { if (app.toast) said = app.toast; });
</script>

{#snippet item(id: Screen & keyof typeof ICONS, name: string, n = 0)}
  <button class="nav" title={name} aria-current={screen === id || above === id ? 'page' : undefined} onclick={() => go(id)}><Icon name={id} /><span>{name}</span>{#if n}{#key n}<i class="badge">{n}</i>{/key}{/if}</button>
{/snippet}

<div class="drag" data-tauri-drag-region></div>
<!-- On a new Mac the first run takes the whole window. Until the state is known, a Mac without the service shows neither. -->
{#if removal.step}<Removed />
{:else if starting()}<Start />
{:else if app.setup || app.running}
<div class="win">
  <nav class="side" aria-label="Main" use:glide={'[aria-current]'}>
    <span class="thumb" aria-hidden="true" hidden></span>
    {#each NAV as [group, items] (group)}
      {#if group}<p class="side-group">{group}</p>{/if}
      {#each items as [id, name] (id)}{@render item(id, name, id === 'approvals' ? asking().length : 0)}{/each}
    {/each}
    <span class="sp"></span>
    {@render item('settings', 'Settings')}
    {#if !app.running}
      <div class="guard" data-off="bad"><Icon name="shieldoff" size={20} /><div style="flex:1"><b>Not running</b></div></div>
    {:else if app.updating}
      <div class="guard"><Icon name="shield" size={20} /><div style="flex:1"><b>Updating…</b></div></div>
    {:else if isOff()}
      <div class="guard" data-off="bad"><Icon name="shieldoff" size={20} /><div style="flex:1"><b>Off</b></div><button class="btn sm ghost" onclick={turnOn}>Turn on</button></div>
    {:else if app.data}
      <div class="guard" class:paused data-off={paused || app.data.status.protection !== 'on' ? '' : undefined}>
        <Icon name={paused ? 'shieldpause' : app.data.status.protection === 'on' ? 'shieldok' : 'shield'} size={20} />
        <div style="flex:1"><b>{paused ? 'Wait paused' : app.data.status.protection !== 'on' ? 'Offline' : app.data.status.wait_days ? 'Protected' : 'No wait'}</b>{#if paused}<small>Until {clock(paused)}</small>{/if}</div>
        {#if app.data.status.wait_days}<button class="btn sm ghost" onclick={pause}>{paused ? 'Resume' : 'Pause'}</button>{/if}
      </div>
    {/if}
  </nav>
  <main class="main" bind:this={main}>{#key screen}<div class="page" use:top={returned}>
    {#if BELOW_SETTINGS.includes(screen) && app.running}<button class="btn sm ghost back" onclick={() => go('settings')}><Icon name="back" size={14} />Settings</button>{/if}
    {#if outdated() && app.running && screen === 'overview'}<div class="callout held update"><Icon name="warn" /><span><b>One more step to finish the update.</b> A part of Guardian Shield is still the old version, so some screens don’t work yet.</span><button class="btn sm primary" disabled={app.updating} onclick={update}>{app.updating ? 'Updating…' : 'Update now'}</button></div>{/if}
    {#if app.running && screen === 'overview'}<NotificationReminder />{/if}
    {#if app.data || WITHOUT_SERVICE.includes(screen)}<Current />{/if}</div>{/key}</main>
</div>
{/if}
{#if app.details}<div class="floating" out:linger|global>{#key app.details}<Details />{/key}</div>{/if}
{#if app.sheet}<div class="floating" out:linger|global><Sheet /></div>{/if}
<div class="toast" class:on={app.toast} role="status" aria-live="polite" ontransitionend={() => { if (!app.toast) said = ''; }}>{app.toast || said}</div>
