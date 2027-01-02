<script lang="ts">
  import { failed } from '../lib/failed';
  import Icon from '../lib/Icon.svelte';
  import NewsCard from '../lib/NewsCard.svelte';
  import { rise } from '../lib/motion';
  import { where } from '../lib/mode/mode';
  import { repositories, unseen } from '../lib/settings/known.svelte';
  import { app, asking, go, isOff } from '../lib/state.svelte';
  import { ago, clock, folder, plural, size, words } from '../lib/text';

  const d = $derived(app.data!);
  $effect(() => { void app.version; void repositories.load(); });
  const waiting = $derived(asking());
  const total = $derived(d.lanes.reduce((a, l) => a + l.bars.reduce((x, y) => x + y, 0), 0));
  const malware = $derived(d.blocked.filter((b) => b.reason === 'malware' && d.now - b.at < 86_400).length);
  const rows = $derived([
    ...(d.status.port_taken ? [{ title: 'Another program holds the port', text: 'It may answer your tools instead of Guardian Shield', go: () => go('settings') }] : []),
    ...(d.incident ? [{ title: 'Am I hit?', text: 'What was found, and what to do in which order', go: () => go('hit') }] : []),
    ...d.malware.map((m) => ({ title: `${m.package} is malware`, text: m.projects.map(folder).join(', ') || m.version, go: () => go('packages', '', 'problem') })),
    ...(d.moved ?? []).slice(0, 3).map((m) => ({ title: `${m.package} ${m.version} moved`, text: 'The same version now stands for other code. Don’t update yet', go: () => (app.details = m) })),
    ...(d.differing ?? []).slice(0, 3).map((f) => ({ title: `${f.package} differs`, text: 'The downloaded file is not the one listed. It was not blocked', go: () => (app.details = f) })),
    ...waiting.slice(0, 4).map((w) => ({ title: w.package, text: w.fixes.length ? 'Fixes a known problem' : w.why === 'other-signer' ? 'Signed with a new key' : w.why ? 'Not signed' : w.published ? `Came out ${ago(w.published, d.now)}` : 'Has no known publish date', go: () => go('approvals', w.id) })),
    ...(d.problems ? [{ title: `${plural(d.problems, 'package has', 'packages have')} known problems`, text: d.fixable === d.problems ? 'All have a fixed version' : `${d.fixable.toLocaleString('en-US')} have a fixed version`, go: () => go('packages', '', 'problem') }] : []),
    ...(unseen().length ? [{ title: `${plural(unseen().length, 'repository isn’t', 'repositories aren’t')} checked`, text: 'Your projects use more than the public registries', go: () => go('repositories') }] : []),
    ...failed(d.not_set_up).slice(0, 3).map((f) => ({ title: `${f.tool} couldn’t download`, text: `${f.projects.length ? `In ${folder(f.projects[0])}, ` : ''}${ago(f.at, d.now)}. ${d.status.tools_ask ? 'It is not set to ask Guardian Shield' : 'It didn’t accept the certificate'}`, go: () => go('setup') })),
  ]);
  const title = $derived(
    isOff() ? 'Protection is off.'
      : d.status.port_taken ? 'Downloads are at risk.'
      : d.status.paused_until ? `The ${d.status.wait_days}-day wait is paused.`
      : d.malware.length ? `${words(d.malware.length, 'package is', 'packages are')} malware.`
      : d.incident ? 'Malware may be on this Mac.'
      : d.moved?.length ? `${words(d.moved.length, 'version has', 'versions have')} moved.`
      : waiting.length ? `${words(waiting.length, 'package is', 'packages are')} waiting for you.`
      : d.problems ? `${words(d.problems, 'package has', 'packages have')} known problems.`
      : d.differing?.length ? `${words(d.differing.length, 'download is', 'downloads are')} not as listed.`
      : rows.length ? 'Nothing is urgent.'
      : 'Nothing needs you.');
  const text = $derived(
    isOff() ? 'Packages download unchecked, malware included.'
      : d.status.port_taken ? 'Another program holds the port that your tools ask. It could hand them any package.'
      : d.status.paused_until ? `New versions come through until ${clock(d.status.paused_until)}. Known malware is still blocked.`
      : d.malware.length ? `They were downloaded before this was known. ${d.revoke_warning ?? 'Look at them first.'}`
      : d.incident ? 'See Am I hit? for what was found and what to do.'
      : d.moved?.length ? 'A released version should never change. Look before you update.'
      : (total ? `${plural(total, 'download')} came through checked in the last 24 hours.` : 'No package was downloaded in the last 24 hours.')
        + (malware ? ` ${words(malware, 'malware download was', 'malware downloads were')} stopped.` : ''));
  const label = (hours: number) => clock(d.now - hours * 3600);
</script>

<div class="head"><div><h1>{title}</h1><p class="lead">{text}</p></div></div>
<div class="cols">
  <div>
    <section class="sec">
      <header><h3>Last 24 hours</h3><span>Files downloaded{d.bytes ? `, ${size(d.bytes)}` : ''}</span></header>
      <div class="card" use:rise={'day'}>
        {#each d.lanes as l (l.id)}
          {@const max = Math.max(...l.bars, 1)}
          {@const n = l.bars.reduce((a, b) => a + b, 0)}
          <button class="lane" onclick={() => go('packages', '', 'all', l.id)} aria-label="{l.name}: {n} files in 24 hours">
            <span><b>{l.name}</b><small>{l.projects ? plural(l.projects, 'project') : n ? '' : 'Quiet'}</small></span>
            <span class="track">
              {#each l.bars as b, i}{#if b}<i style="left:{(i / 24) * 100 + 0.5}%;height:{Math.max(10, (b / max) * 84)}%"></i>{/if}{/each}
              {#each l.marks as m}<u class:bad={m.bad} style="left:{((m.hour + 0.5) / 24) * 100}%"></u>{/each}
            </span>
            <span class="num">{n.toLocaleString('en-US')}</span>
          </button>
        {/each}
        <div class="axis"><span></span><div>{#each [24, 12] as h}<span>{label(h)}</span>{/each}<em>Now</em></div><span></span></div>
      </div>
      <div class="key"><span><i></i>Checked and passed</span><span><i class="h"></i>Had to wait</span><span><i class="b"></i>Blocked</span></div>
      <p class="key">{d.status.tools_ask ? `Your tools ask ${where(d.status.tools_ask)}${d.status.tools_ask.startsWith('http:') ? ', without https' : ''}. macOS trusts no certificate of ours.` : 'Downloads are read through a certificate that macOS trusts. It works only for package registries.'}</p>
      <p class="key">Swift packages are only checked afterwards, from the lockfiles in your project folders. For PHP, an install from an existing composer.lock isn’t held back.{d.lanes.some((l) => l.id === 'homebrew') ? ' Homebrew’s apps (casks) are only compared after the download, never blocked.' : ''} Container images aren’t protected yet.{d.status.other_machines ? ' A virtual machine is running. Downloads inside it aren’t checked.' : ''}</p>
    </section>
  </div>
  <div>
    <section class="sec">
      <header><h3>Needs you</h3></header>
      <div class="card">
        {#each rows as r}
          <button class="row" onclick={r.go}><span class="m"><b>{r.title}</b><small>{r.text}</small></span><Icon name="chev" size={15} tone="dim" /></button>
        {:else}
          <p class="empty">All done.</p>
        {/each}
      </div>
    </section>
    <NewsCard />
  </div>
</div>
