<script lang="ts">
  import Name from '../lib/Name.svelte';
  import { uninstall } from '../lib/uninstall/uninstall.svelte';
  import { ask, call, type Choice, type Settings } from '../lib/api';
  import Find from '../lib/Find.svelte';
  import Icon from '../lib/Icon.svelte';
  import How from '../lib/mode/How.svelte';
  import Import from '../lib/Import.svelte';
  import Seg from '../lib/Seg.svelte';
  import Choices from '../lib/settings/Choice.svelte';
  import Never from '../lib/settings/Never.svelte';
  import Mirrors from '../lib/settings/Mirrors.svelte';
  import PackageForm from '../lib/settings/PackageForm.svelte';
  import RepositoriesRow from '../lib/settings/RepositoriesRow.svelte';
  import Report from '../lib/settings/Report.svelte';
  import { accent, ACCENTS, setAccent } from '../lib/accent.svelte';
  import { glide } from '../lib/motion';
  import { act, allow, app, fail, go, inspect, isOff, outdated, refresh, showEarly, toast, trust, turnOn, update } from '../lib/state.svelte';
  import { ago, clock, span, fits } from '../lib/text';
  import { action, allow as allowNotifications, notifications } from '../lib/notifications.svelte';

  let s = $state<Settings | null>(null);
  let failed = $state(false);
  const login = $derived(app.setup?.login ?? false);
  void inspect();
  $effect(() => {
    void app.version;
    void ask<Settings>('settings').then((a) => (s = a)).catch(() => (failed = true));
  });

  const how = async (a: Settings['approvals'][number]) => {
    if (!(await showEarly({ ecosystem: a.ecosystem!, package: a.package!, version: a.version! }))) toast('Run the install again. None of your package managers waits on its own.');
  };
  const AGES = [3, 7, 14];
  const days = (n: number) => (n === 1 ? '1 day' : `${n} days`);
  const HOLDS: [number, string][] = [[0, 'Off'], [1, '1 min'], [5, '5 min'], [15, '15 min']];
  // A download is only held while the person can be told about it.
  const unheard = $derived(notifications() && notifications() !== 'allowed' ? notifications() : null);
  // -1 stands for a number of days of one's own.
  const own = $derived(s && s.min_age > 0 && !AGES.includes(s.min_age) ? s.min_age : 0);
  const ages = $derived<[number, string][]>([...AGES.map((n): [number, string] => [n, days(n)]), [-1, own ? days(own) : 'Custom']]);
  const setAge = (n: number) => act(n ? `New versions wait ${days(n)}` : 'New versions no longer wait', 'set', { key: 'min_age', value: n * 86_400 });
  const custom = () => (app.sheet = {
    title: 'How long should new versions wait?', text: 'Seven days catch most malware. Fewer than three are often too short for anyone to notice it.',
    days: s!.min_age || 7, button: 'Save', done: setAge,
  });
  const noWait = () => (app.sheet = {
    title: 'Stop waiting for new versions?', bad: true, word: 'no wait', button: 'Turn off the wait',
    text: 'Every version comes through the moment it is published. Known malware is still blocked, but new malware is unknown in its first hours or days. That is what the wait protects you from.',
    done: () => setAge(0),
  });
  // Nothing is chosen until the answer is here, so the thumb doesn't travel on its own.
  let look = $state('');
  void call<string>('theme', { name: null }).then((t) => (look = t)).catch(() => {});
  const LOOKS: [string, string][] = [['system', 'Like macOS'], ['light', 'Light'], ['dark', 'Dark']];
  const setLook = (name: string) => call<string>('theme', { name }).then((t) => (look = t)).catch((e) => fail(e));
  const parts = $derived.by(() => {
    const p = app.setup;
    if (!p) return [];
    const open = p.tools.filter((t) => t.state !== 'ready').length;
    return [
      ['Background service', !p.installed ? 'Not installed' : p.service && p.trusted ? 'Up to date' : 'Update needed', p.service && p.trusted],
      ['Network extension', p.extension !== 'on' ? 'Off' : p.extension_old ? 'Update needed' : 'Up to date', p.extension === 'on' && !p.extension_old],
      ['Your tools', open ? `${open} not connected` : 'Connected', !open],
      ['The guardian command', p.command ? 'Installed' : 'Not installed', p.command ? true : null],
    ] as [string, string, boolean | null][];
  });
  const KEEP: [number, string][] = [7, 14, 30, 90].map((n) => [n, days(n)]);
  const EVERY: [number, string][] = [[3600, 'Hourly'], [21_600, 'Every 6 hours'], [86_400, 'Daily']];
  // Google publishes these itself, and only its own repository serves them.
  const GOOGLE = ['androidx.*', 'com.google.*'];
  const google = $derived(!!s && GOOGLE.every((g) => s!.trusted.some((t) => t.ecosystem === 'maven' && t.pattern === g)));
  const offerGoogle = $derived(google || !!app.data?.lanes.some((l) => l.id === 'maven'));
  // The switch stands for both of its patterns, so they are not listed again.
  const trusted = $derived(s?.trusted.filter((t) => !(google && t.ecosystem === 'maven' && GOOGLE.includes(t.pattern))) ?? []);
  let allowedSearch = $state('');
  const foundTrusted = $derived(trusted.filter((t) => fits(allowedSearch, t.pattern, t.name)));
  const foundUnsigned = $derived((s?.unsigned ?? []).filter((t) => fits(allowedSearch, t.pattern, t.name)));
  const foundApprovals = $derived((s?.approvals ?? []).filter((a) => fits(allowedSearch, a.package, a.version, a.name)));
  const until = (a: Settings['approvals'][number]) => (a.once && a.expires ? `for one install, until ${clock(a.expires)} at the latest` : a.expires ? `until ${clock(a.expires)}` : a.old_enough_at ? `would wait another ${span(a.old_enough_at - (app.data?.now ?? Date.now() / 1000))}. Then this is removed.` : '');
  async function trustGoogle() {
    if (!google) return trust('maven', 'Google', GOOGLE);
    for (const pattern of GOOGLE) if (!(await act('Google’s new versions wait again', 'untrust', { ecosystem: 'maven', pattern }))) return;
  }
  let adding = $state(false);
  /** One version is allowed at once. Every new version is trust, which explains itself before it asks. */
  async function addAllowed(ecosystem: string, name: string, version: string) {
    if (version) await allow({ ecosystem, package: name, version }, true);
    else trust(ecosystem, name, [name]);
    return true;
  }
  async function toggleLogin() {
    try { await call('login', { on: !login }); } catch (e) { fail(e); }
    await inspect();
  }
  type Way = 'password' | 'fingerprint' | 'pin';
  const way = $derived<Way>(s?.pin ? 'pin' : s?.fingerprints ? 'fingerprint' : 'password');
  const finger = $derived(app.setup?.fingerprint || way === 'fingerprint');
  // A PIN is for Macs without Touch ID. One that is set stays here, also if a keyboard with Touch ID comes later.
  const ways = $derived<[Way, string][]>([['password', finger ? 'Fingerprint or password' : 'Password of this Mac'], ...(finger ? [['fingerprint', 'Fingerprint only'] as [Way, string]] : []), ...(!finger || way === 'pin' ? [['pin', 'PIN'] as [Way, string]] : [])]);
  async function confirmWith(next: Way) {
    if (next === way) return;
    try {
      await call('confirm_with', { way: next });
      toast({ fingerprint: 'Only your fingerprint can confirm now', pin: 'Only your PIN can confirm now', password: 'The password of this Mac can confirm now' }[next]);
    } catch (e) { fail(e); }
    await refresh();
  }
  const plain = () => (app.sheet = {
    title: 'Allow repositories without https?', bad: true, word: 'no https', button: 'Allow http',
    text: 'Anyone between you and the server can change a package on its way, and nobody would notice. That includes a shared Wi-Fi. To use one server that has no https, allow only that one under Repositories instead.',
    done: () => act('Repositories without https are allowed', 'set', { key: 'require_https', value: 0 }),
  });
  // The kinds that don't wait on their own.
  const slow = $derived<Choice[]>(s?.waits?.filter((c) => !c.usual) ?? []);
  const off = () => (app.sheet = {
    title: 'Turn off all protection?', bad: true, word: 'turn off', button: 'Turn off protection',
    text: 'Packages download unchecked in every project and container, malware included. It stays off until you turn it on again.',
    done: () => act('Protection is off', 'protection', { on: false }),
  });
</script>

{#snippet toggle(on: boolean, label: string, f: () => unknown)}<button class="toggle" role="switch" aria-checked={on} aria-label={label} onclick={f}></button>{/snippet}

<div class="head"><div><h1>Settings</h1></div></div>
{#if parts.length}
  <section class="sec">
    <header><h3>Installation</h3>{#if s}<span>Version {s.version}</span>{/if}</header>
    <div class="card">
      <div class="parts">{#each parts as [name, state, fine]}<div><small>{name}</small><span class="st {fine === null ? '' : fine ? 'ok' : 'held'}"><Icon name={fine === null ? 'close' : fine ? 'check' : 'warn'} size={13} />{state}</span></div>{/each}</div>
      {#if outdated()}<div class="row"><span class="m"><b>An update is ready to finish</b><small>macOS asks for your password. Downloads fail for a few seconds.</small></span><button class="btn sm primary" disabled={app.updating} onclick={update}>{app.updating ? 'Updating…' : 'Update now'}</button></div>{/if}
      <button class="row" onclick={() => go('setup')}><span class="m"><b>Manage</b><small>Install, update, disconnect or remove each part</small></span><Icon name="chev" size={15} tone="dim" /></button>
    </div>
  </section>
{/if}
{#if s}
  {#if app.setup?.installed}<How {s} />{/if}
  <section class="sec">
    <header><h3>Packages</h3></header>
    <div class="card">
      <div class="row">
        <span class="m"><b>New versions wait</b><small>{s.min_age ? 'Malware is usually found within days' : 'Turned off. New malware can come through before anyone knows it.'}</small></span>
        <Seg label="Minimum age" value={own ? -1 : s.min_age} options={ages} pick={(n) => (n < 0 ? custom() : setAge(n))} />
      </div>
      {#each slow as c (c.ecosystem)}<Choices title="{c.name} waits too" text="Off because it can’t install older versions. With this on, an update fails until its wait is over or you allow it." all={[c]} one={() => act('Saved', 'set', { key: `wait:${c.ecosystem}`, value: c.on ? 0 : 1 })} />{/each}
      {#if s.hold_minutes !== undefined}<div class="row">
        <span class="m"><b>Ask before refusing</b><small>{!s.hold_minutes ? 'A download that you could allow is refused at once' : unheard ? 'Nothing is held, since Guardian Shield may not show notifications.' : 'The download is kept open that long, and you get a notification. Some tools give up sooner.'}</small></span>
        {#if s.hold_minutes && unheard}<button class="btn sm" onclick={allowNotifications}>{action(unheard)}</button>{/if}
        <Seg label="Ask before refusing" value={s.hold_minutes} options={HOLDS} pick={(n) => act(n ? `Downloads wait ${n === 1 ? '1 minute' : `${n} minutes`} for your answer` : 'Refused at once again', 'set', { key: 'hold_minutes', value: n })} />
      </div>{/if}
      <div class="row"><span class="m"><b>Block critical known problems</b><small>Off means they come through and are listed</small></span>{@render toggle(s.block_critical, 'Block critical known problems', () => act('Saved', 'set', { key: 'block_critical', value: s!.block_critical ? 0 : 1 }))}</div>
      {#if s.block_critical && s.block_high !== undefined}<div class="row"><span class="m"><b>Block high known problems too</b><small>Refuses many more versions. You can still allow each one.</small></span>{@render toggle(s.block_high, 'Block high known problems too', () => act('Saved', 'set', { key: 'block_high', value: s!.block_high ? 0 : 1 }))}</div>{/if}
      {#if s.require_https !== undefined}<div class="row"><span class="m"><b>Require https</b><small>{s.require_https ? 'Packages that come without encryption are refused, since anyone on the way could change them' : 'Turned off. Packages can be changed on their way to you.'}</small></span>{@render toggle(s.require_https, 'Require https', () => (s!.require_https ? plain() : act('Packages need https again', 'set', { key: 'require_https', value: 1 })))}</div>{/if}
      {#if s.signed?.length}<Choices title="Only signed packages" text="Strict. A version without a signature waits for your decision." all={s.signed} every={(on) => act('Saved', 'set', { key: 'signed', value: on ? 1 : 0 })} one={(c) => act('Saved', 'set', { key: `signed:${c.ecosystem}`, value: c.on ? 0 : 1 })} />{/if}
      {#if s.old_signatures != null}<div class="row"><span class="m"><b>Accept old signatures</b><small>{s.old_signatures ? 'SHA-1 and keys under 2048 bits count. Both are weaker than what is asked for today.' : 'Off: SHA-1 and keys under 2048 bits don’t count. Many Maven libraries have nothing else, some current ones too, so they wait for your decision.'}</small></span>{@render toggle(s.old_signatures, 'Accept old signatures', () => act('Saved', 'set', { key: 'old_signatures', value: s!.old_signatures ? 0 : 1 }))}</div>{/if}
    </div>
  </section>
  <section class="sec">
    <header><h3>What you allowed</h3></header>
    {#if trusted.length + (s.unsigned?.length ?? 0) + s.approvals.length > 5}<div class="bar"><Find label="Find a package" bind:value={allowedSearch} /></div>{/if}
    <div class="card">
        {#if allowedSearch && !foundTrusted.length && !foundUnsigned.length && !foundApprovals.length}<div class="row"><span class="m"><small>Nothing you allowed matches.</small></span></div>{/if}
        {#if offerGoogle}<div class="row"><span class="m"><b>Trust Google</b><small>Maven and Gradle only. New versions of androidx.* and com.google.* never wait.</small></span>{@render toggle(google, 'Trust Google', trustGoogle)}</div>{/if}
        {#each foundTrusted as t}
          <div class="row"><span class="m"><b><Name text={t.pattern} /></b><small>{t.name}, new versions never wait</small></span><button class="btn sm" onclick={() => act('New versions wait again', 'untrust', { ecosystem: t.ecosystem, pattern: t.pattern })}>Remove</button></div>
        {/each}
        {#each foundUnsigned as t}
          <div class="row"><span class="m"><b><Name text={t.pattern} /></b><small>{t.name}, needs no signature</small></span><button class="btn sm" onclick={() => act('Signatures are needed again', 'rule', { kind: 'unsigned', ecosystem: t.ecosystem, pattern: t.pattern, on: false })}>Remove</button></div>
        {/each}
        {#each foundApprovals as a (a.id)}
          <div class="row"><span class="m"><b>{a.package ? `${a.package} ${a.version ?? ''}` : 'All new versions'}</b><small>{[a.name, until(a)].filter(Boolean).join(', ')}</small></span>{#if a.ecosystem && a.package && a.version}<button class="btn sm ghost" onclick={() => how(a)}>How to install</button>{/if}<button class="btn sm" onclick={() => act('Removed', 'revoke', { id: a.id })}>Remove</button></div>
        {/each}
      {#if adding}
        <PackageForm button="Allow" versions add={addAllowed} close={() => (adding = false)} />
      {:else}
        <div class="row"><span class="m"><b>Allow a package</b><small>One version of it, or every new version without the wait. Known malware stays blocked.</small></span><button class="btn sm" onclick={() => (adding = true)}>Add…</button></div>
      {/if}
    </div>
  </section>
  {#if s.denied}<Never denied={s.denied} />{/if}
  <RepositoriesRow />
  <Mirrors />
  <section class="sec">
    <header><h3>Your approval</h3></header>
    <div class="card"><div class="row">
      <span class="m"><b>Confirm with</b><small>{finger ? 'With fingerprint only, nobody who knows your password can approve anything here. That includes agents.' : 'With a PIN of its own, nobody who knows the password of this Mac can approve anything here. That includes agents.'}</small></span>
      <Seg label="Confirm with" value={way} options={ways} pick={confirmWith} />
    </div></div>
  </section>
  <section class="sec">
    <header><h3>Security data</h3></header>
    <div class="card">
      <div class="row">
        <span class="m"><b>{s.advisories_checked ? `Updated ${ago(s.advisories_checked, app.data?.now ?? s.advisories_checked)}` : 'Not loaded yet'}</b><small>{(app.data?.status.advisories ?? 0).toLocaleString('en-US')} advisories from OSV and Homebrew. Your package names never leave this Mac.</small></span>
        <Seg label="How often" value={s.interval} options={EVERY} pick={(v) => act('Saved', 'set', { key: 'advisory_interval', value: v })} />
      </div>
    </div>
  </section>
  <section class="sec">
    <header><h3>News</h3></header>
    <div class="card"><button class="row" onclick={() => go('alerts')}><span class="m"><b>Alerts and feeds</b><small>Attacks and breaches to see, and which of them to be told about</small></span><Icon name="chev" size={15} tone="dim" /></button></div>
  </section>
  <section class="sec">
    <header><h3>Existing projects</h3><span>Repeats every 6 hours</span></header>
    <Import />
    <div class="card" style="margin-top:10px"><div class="row">
      <span class="m"><b>Keep deleted projects</b><small>How long a project stays after its folder is gone. New reports about its packages still reach you until then. Malware is reported even later.</small></span>
      <Seg label="Keep deleted projects" value={s.keep_deleted} options={KEEP} pick={(n) => act('Saved', 'set', { key: 'keep_deleted', value: n })} />
    </div></div>
  </section>
  <section class="sec">
    <header><h3>This app</h3></header>
    <div class="card">
      <div class="row"><span class="m"><b>Appearance</b></span><Seg label="Appearance" value={look} options={LOOKS} pick={setLook} /></div>
      <div class="row">
        <span class="m"><b>Accent color</b><small>{accent.name}</small></span>
        <div class="swatches" role="group" aria-label="Accent color" use:glide={'[aria-pressed="true"]'}>
          <span class="thumb" aria-hidden="true" hidden></span>
          {#each ACCENTS as [id, name] (id)}<button type="button" data-accent={id} aria-label={name} title={name} aria-pressed={accent.id === id} onclick={() => setAccent(id)}></button>{/each}
        </div>
      </div>
      <div class="row"><span class="m"><b>Open at login</b><small>Starts quietly in the menu bar, without a window, and tells you when something waits. Protection runs either way.</small></span>{@render toggle(login, 'Open at login', toggleLogin)}</div>
      <button class="row" onclick={() => go('history')}><span class="m"><b>History</b><small>What was allowed or changed, when and by whom</small></span><Icon name="chev" size={15} tone="dim" /></button>
      <div class="row"><span class="m"><b>Detailed log</b><small>Writes down every download. Turn it on while you look for a problem.</small></span>{@render toggle(s.detailed_log, 'Detailed log', () => act('Saved', 'set', { key: 'detailed_log', value: s!.detailed_log ? 0 : 1 }))}</div>
      <Report />
    </div>
  </section>
{/if}
{#if s || failed}
<section class="sec">
  <header><h3>Danger</h3></header>
  <div class="card danger">
    {#if s}
      <div class="row">
        <Icon name="approvals" tone="bad" />
        <span class="m"><b>{s.min_age ? 'Turn off the wait for new versions' : 'New versions don’t wait'}</b><small>{s.min_age ? 'Known malware is still blocked, but new malware is not known yet' : 'New malware can come through before anyone knows it'}</small></span>
        {#if s.min_age}<button class="btn sm danger" onclick={noWait}>Turn off…</button>{:else}<button class="btn sm primary" onclick={() => setAge(7)}>Wait 7 days again</button>{/if}
      </div>
    {/if}
    <div class="row">
      <Icon name="shieldoff" tone="bad" />
      <span class="m"><b>{isOff() ? 'All protection is off' : 'Turn off all protection'}</b><small>{isOff() ? 'Packages download unchecked, malware included' : 'Stops every check, malware included, until you turn it on again'}</small></span>
      {#if isOff()}<button class="btn sm primary" onclick={turnOn}>Turn on again</button>{:else}<button class="btn sm danger" onclick={off}>Turn off…</button>{/if}
    </div>
    <div class="row">
      <Icon name="stop" tone="bad" />
      <span class="m"><b>Remove Guardian Shield</b><small>Takes every part off this Mac and restores the settings of your tools</small></span>
      <button class="btn sm danger" onclick={uninstall}>Remove…</button>
    </div>
  </div>
</section>
{/if}
