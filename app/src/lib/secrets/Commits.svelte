<script lang="ts">
  // Whether commits are checked for secrets and pinned versions, what that stopped, and what a person let through.
  import { ask, call, explain, type CommitCheck, type Commits, type Stopped } from '../api';
  type Extras = Pick<CommitCheck, 'strict' | 'named'>;
  import Find from '../Find.svelte';
  import NoMatch from '../NoMatch.svelte';
  import Picker from '../Pick.svelte';
  import { act, app, fail, toast } from '../state.svelte';
  import { ago, choices, fits, folder, home, plural } from '../text';
  import * as store from './store';

  let check = $state.raw<CommitCheck | null>(null), data = $state.raw<Commits | null>(null);
  let error = $state('');

  async function load() {
    try { check = await call<CommitCheck>('commit_check'); } catch (e) { fail(e); }
    // Without the service, the switch still works.
    try { data = await ask<Commits>('commits'); error = ''; } catch (e) { data = null; error = explain(e); }
  }
  // The service tells when something was stopped or allowed.
  $effect(() => { void app.version; void load(); });

  // What is on besides the check. A change names only its own switch, so the others stay.
  async function set(on: boolean, change: Partial<Extras>, said: string) {
    try {
      await call('set_commit_check', { on, strict: check!.strict, named: check!.named, ...change });
      store.rememberOffer();
      toast(said);
    } catch (e) { fail(e); }
    await load();
  }
  function turnOn(title: string, p: CommitCheck['preview'], change: Partial<Extras>, said: string) {
    app.sheet = {
      title, button: 'Turn on',
      text: `These lines are added to your Git settings. No repository is changed. Turning it off takes them out again and leaves the rest as it was.${data?.pinned ? ' The check also stops commits that add versions that are not pinned, which you can turn off.' : ''}`,
      lines: [{ file: home(p.file), add: p.lines }], done: () => set(true, change, said),
    };
  }

  const covered = $derived(check?.gits.filter((g) => g.covered) ?? []);
  const uncovered = $derived(check?.gits.filter((g) => !g.covered) ?? []);
  const gitName = (path: string) => path.includes('CommandLineTools') ? 'Apple’s Git' : path.includes('Xcode') ? 'Xcode’s Git' : path.startsWith('/opt/homebrew') ? 'Homebrew’s Git' : path;
  const asked = $derived(data?.stopped.filter((s) => s.note).length ?? 0);
  const isPin = (s: { kind: string }) => s.kind.startsWith('unpinned ');
  const pins = $derived(data?.stopped.filter(isPin).length ?? 0);
  const secrets = $derived((data?.stopped.length ?? 0) - pins);
  const counted = $derived([secrets ? plural(secrets, 'secret') : '', pins ? plural(pins, 'open version') : ''].filter(Boolean).join(' and '));
  const head = $derived<[string, string]>(
    !check ? ['Commits', '']
    : !check.on ? ['Commits are not checked.', 'A token or key that is committed stays in the history, also after you delete the line.']
    : [data?.stopped.length ? `${counted} stopped.${asked ? ` ${asked} ${asked === 1 ? 'needs' : 'need'} you.` : ''}` : 'Commits are checked for secrets.', `A commit that would add a secret${data?.pinned ? ' or a version that is not pinned' : ''} is stopped before it is made. Nothing leaves your Mac.`]);
  // As Git's message has it, but at the start of a line. npm keeps its own spelling.
  const capital = (kind: string) => kind.replace(/^(private|secret|unpinned)/, (w) => w[0].toUpperCase() + w.slice(1));
  // The services come from the check itself, the best known first.
  const stops = $derived(check?.services.filter((s) => s.stops).map((s) => s.name) ?? []);
  const warns = $derived(check?.services.filter((s) => !s.stops).map((s) => s.name) ?? []);
  const few = (names: string[]) => [names.slice(0, -1).join(', '), ...names.slice(-1)].filter(Boolean).join(' and ');
  let search = $state(''), repository = $state('all');
  function reset() { search = ''; repository = 'all'; }
  const entries = $derived([...(data?.stopped ?? []), ...(data?.allowed ?? [])]);
  const stopped = $derived((data?.stopped ?? []).filter((s) => (repository === 'all' || s.repository === repository) && fits(search, s.kind, s.hint, s.file, folder(s.repository), s.note)));
  // What is allowed everywhere belongs to no repository, so it stays with every one.
  const allowed = $derived((data?.allowed ?? []).filter((p) => (repository === 'all' || p.everywhere || p.repository === repository) && fits(search, p.kind, p.hint, p.file, p.everywhere ? 'everywhere' : folder(p.repository))));
  const where = (s: Stopped) => `${s.file}${s.line ? `, line ${s.line}` : ''} · ${folder(s.repository)}`;
</script>

{#snippet toggle(on: boolean, label: string, off: boolean, f: () => unknown)}<button class="toggle" role="switch" aria-checked={on} aria-label={label} disabled={off} onclick={f}></button>{/snippet}

<div class="head"><div aria-live="polite"><h1>{head[0]}</h1><p class="lead">{head[1]}</p></div></div>

{#if check}
  <section class="sec">
    <div class="card">
      <div class="row">
        <span class="m"><b>Check commits for secrets</b><small>In all repositories of this account. Adds a few lines to {home(check.preview.file)}, shown before they are written.</small></span>
        {@render toggle(check.on, 'Check commits for secrets', !!check.problem || (!check.on && !covered.length), () => (check!.on ? set(false, {}, 'Commits are no longer checked') : turnOn('Check commits for secrets?', check!.preview, { strict: false, named: false }, 'Commits are checked')))}
      </div>
      <div class="row">
        <span class="m"><b>Also stop commits that skip hooks</b><small>Catches --no-verify, rebase and cherry-pick. Each commit takes a moment longer.</small></span>
        {@render toggle(check.strict, 'Also stop commits that skip hooks', !check.on, () => (check!.strict
          ? set(true, { strict: false }, 'Commits that skip hooks are no longer stopped')
          : turnOn('Also stop commits that skip hooks?', check!.strict_preview, { strict: true }, 'Commits that skip hooks are stopped too')))}
      </div>
      <div class="row">
        <span class="m"><b>Also warn about passwords by name</b><small>Looks for lines such as password = "…". It guesses, so expect false alarms. It never stops a commit.</small></span>
        {@render toggle(check.named, 'Also warn about passwords by name', !check.on, () => (check!.named
          ? set(true, { named: false }, 'Passwords by name are no longer warned about')
          : turnOn('Also warn about passwords by name?', check!.named_preview, { named: true }, 'Passwords by name are warned about')))}
      </div>
      {#if data?.pinned !== undefined}
        <div class="row">
          <span class="m"><b>Require pinned versions</b><small>Stops a commit that adds a range, a “latest” or a branch instead of one version, a GitHub action without the full hash of a commit, or a container image without a digest. What is already there stays.</small></span>
          {@render toggle(data.pinned, 'Require pinned versions', !check.on, () => act(data!.pinned ? 'Versions no longer have to be pinned' : 'Versions have to be pinned', 'set', { key: 'require_pinned', value: data!.pinned ? 0 : 1 }))}
        </div>
      {/if}
    </div>
    {#if check.problem}<div class="callout held">{check.problem}</div>{/if}
    {#if check.on && !check.current}<div class="callout held"><span class="m">The lines in your Git settings are from another version.</span><button class="btn sm" onclick={() => set(true, {}, 'Commits are checked')}>Update them</button></div>{/if}
    {#if uncovered.length}<div class="callout held">Not checked: commits made with {uncovered.map((g) => `${gitName(g.path)} ${g.version.split(' ')[0]}`).join(' and ')}. That needs Git 2.54 or newer.</div>
    {:else if !covered.length}<div class="callout held">No Git that can do this was found. It needs Git 2.54 or newer.</div>{/if}
  </section>
{/if}

{#if error}<div class="callout held">{error}</div>{/if}

{#if entries.length > 1}
  <div class="bar">
    <Find label="Find a secret" bind:value={search} />
    <Picker label="Repository" all="All repositories" value={repository} options={choices(entries.map((e) => e.repository), folder)} pick={(id) => (repository = id)} />
  </div>
  {#if !stopped.length && !allowed.length}<NoMatch what="secrets" clear={reset} />{/if}
{/if}

{#if stopped.length}
  <section class="sec">
    <header><h3>Stopped</h3><span>Kept for 30 days</span></header>
    <div class="card">
      {#each stopped as s (s.id)}
        <div class="row stopped">
          <span class="m"><b>{capital(s.kind)} {s.hint}</b><small>{where(s)} · {ago(s.at, data!.now)}</small>{#if s.note}<small class="note">An agent asks to let it through: “{s.note}”</small>{/if}</span>
          <span class="buttons">
            <button class="btn sm" onclick={() => act('Allowed. Commit again.', 'allow-secret', { id: s.id, everywhere: false })}>Allow in this file</button>
            <button class="btn sm ghost" onclick={() => act('Allowed everywhere. Commit again.', 'allow-secret', { id: s.id, everywhere: true })}>Everywhere</button>
            <button class="btn sm ghost" onclick={() => act('Removed from the list', 'dismiss-stopped', { id: s.id })}>Dismiss</button>
          </span>
        </div>
      {/each}
    </div>
    <p class="hint">{#if secrets}Take a real secret out of the file. If it was ever pushed, replace it where you got it. {/if}{#if pins}Name one exact version, the full hash of a commit for a GitHub action or a Git address, or the digest of a container image.{/if}</p>
  </section>
{/if}

{#if allowed.length}
  <section class="sec">
    <header><h3>Allowed strings</h3><span>Only a fingerprint is kept, never the text itself</span></header>
    <div class="card">
      {#each allowed as p (p.id)}
        <div class="row">
          <span class="m"><b>{capital(p.kind)} {p.hint}</b><small>{p.everywhere ? 'Everywhere' : `${p.file} · ${folder(p.repository)}`} · {ago(p.at, data!.now)}</small></span>
          <button class="btn sm" aria-label="Remove {p.kind} {p.hint}" onclick={() => act('Removed. It stops commits again.', 'disallow-secret', { id: p.id })}>Remove</button>
        </div>
      {/each}
    </div>
  </section>
{/if}

{#if check}
  <section class="sec">
    <header><h3>What it catches</h3></header>
    <div class="card">
      <div class="row"><span class="m"><b>Stops a commit</b><small>Private keys, and tokens of {stops.length} services, among them {few(stops.slice(0, 5))}</small></span></div>
      {#if data?.pinned}<div class="row"><span class="m"><b>Stops a commit that adds open versions</b><small>In the manifests of npm, Python, Cargo, Gradle, Maven, NuGet, Dart, Composer, Ruby, Elixir, Erlang and Swift, and Git repositories named for Haskell and R; actions in GitHub workflows without a commit hash; container images without a digest in Dockerfiles, Compose files and workflows; and @latest in workflows, scripts and Dockerfiles</small></span></div>{/if}
      <div class="row"><span class="m"><b>Only warns</b><small>{check.named ? 'Passwords, tokens and keys that only their name gives away, passwords' : 'Passwords'} in connection addresses, signed web tokens, Google API keys, Stripe test keys, added .env files, and tokens of {warns.length} more services, among them {few(warns.slice(0, 3))}</small></span></div>
      <div class="row"><span class="m"><b>What it can’t do</b><small>It prevents accidents, not intent: a program that runs as you can get around it. Some apps bring their own Git and may never call it. Changes made on the web are not checked. {check.named ? 'A secret without a form of its own is only guessed at from its name, so some are missed.' : 'A secret without a form of its own, such as a password in a setting, is only looked for if you turn on the warning by name.'} Only what a commit adds is looked at, and no provider is asked whether a token is real.</small></span></div>
      <details>
        <summary>All services</summary>
        <div class="row"><span class="m"><b>Stops a commit</b><small>{stops.join(', ')}</small></span></div>
        <div class="row"><span class="m"><b>Only warns</b><small>{warns.join(', ')}</small></span></div>
      </details>
    </div>
  </section>
{/if}

<style>
  .stopped { flex-wrap: wrap; }
  .stopped .m { flex: 1 1 260px; }
  .buttons { display: flex; flex-wrap: wrap; gap: 6px; }
  .row b, .row small { overflow-wrap: anywhere; }
  .row .m .note { color: var(--warn); }
  .callout .m { flex: 1; }
  details { border-top: 1px solid var(--line); }
  summary { padding: 11px 16px; color: var(--text-2); font-size: 13px; cursor: pointer; }
  summary:hover { background: var(--hover); }
  details .row { border-top: 1px solid var(--line); }
  .hint { margin-top: 8px; color: var(--text-3); font-size: 12.5px; }
  .toggle:disabled { opacity: .5; cursor: default; }
</style>
