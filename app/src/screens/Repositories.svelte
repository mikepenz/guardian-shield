<script lang="ts">
  import { call, type Repository } from '../lib/api';
  import Find from '../lib/Find.svelte';
  import NoMatch from '../lib/NoMatch.svelte';
  import { act, app, fail, refresh, toast } from '../lib/state.svelte';
  import { fits, names, plural } from '../lib/text';
  import { open, repositories } from '../lib/settings/known.svelte';

  const all = $derived(repositories.all ?? []);
  let busy = $state(false);
  let search = $state('');
  const found = $derived(all.filter((r) => fits(search, r.address, r.name, ...r.places)));
  $effect(() => { void app.version; void repositories.load(); });
  $effect(() => { if (all.length) repositories.see(); });

  const checked = $derived(all.filter((r) => r.status === 'checked').map((r) => r.id));
  async function check(ids: number[], done: string) {
    if (busy) return;
    busy = true;
    try { await call('check_repositories', { ids }); toast(done, 6000); } catch (e) { fail(e); }
    busy = false;
    await refresh();
  }
  const add = (more: Repository[]) => (app.sheet = {
    title: more.length === 1 ? `Check ${more[0].host}?` : `Check ${more.length} repositories?`, button: 'Continue',
    text: 'Malware is blocked there and new versions wait, as with the public registries. Your sign-in is passed on to that server and never kept. macOS asks for your password, because this needs a certificate for the new servers. Restart Gradle and your IDE afterwards.',
    done: () => check([...checked, ...more.map((r) => r.id)], 'Checked from now on. Restart Gradle and your IDE.'),
  });
  const stop = (r: Repository) => (app.sheet = {
    title: `Stop checking ${r.host}?`, bad: true, button: 'Stop checking',
    text: 'Packages from there download unchecked, malware included.',
    done: () => check(checked.filter((id) => id !== r.id), `${r.host} is no longer checked`),
  });
  const allow = (r: Repository) => (app.sheet = {
    title: `Allow ${r.host} without https?`, bad: true, button: 'Allow',
    text: 'Anyone between you and this server can change a package on its way, and nobody would notice. Packages from there are not checked either. If the server has an https address, use that one instead.',
    done: () => act(`${r.host} is allowed without https`, 'allow-repository', { id: r.id, on: true }),
  });
  const refuse = (r: Repository) => act(`${r.host} needs https again`, 'allow-repository', { id: r.id, on: false });
  const waits = (r: Repository) => act(r.waits ? `New versions from ${r.host} no longer wait` : `New versions from ${r.host} wait again`, 'repository-waits', { id: r.id, on: !r.waits });
  const LABEL = { checked: ['ok', 'Checked'], open: ['', 'Not checked'], refused: ['bad', 'Refused, no https'], unsafe: ['held', 'No https'] } as const;
  const GROUPS: [string, string, Repository['status'][]][] = [
    ['Not checked', 'Packages from there come through unchecked', ['open']],
    ['Checked', 'Malware is blocked and new versions wait', ['checked']],
    ['Without https', 'Anyone on the way could change a package', ['unsafe', 'refused']],
  ];
</script>

{#snippet entry(r: Repository)}
  {@const [tone, label] = LABEL[r.status]}
  <div class="row entry">
    <span class="m"><b class="url">{r.address}</b>
      <small>{r.name}{#if r.places.length}, <span title={r.places.join('\n')}>{r.places.length === 1 ? names(r.places) : `used in ${plural(r.places.length, 'place')}`}</span>{/if}</small>
      {#if r.status === 'open' && !r.can_be_checked}<small>It can’t be checked, because its address means another device on every network.</small>{/if}
      {#if r.status === 'checked'}<label class="wait"><button class="toggle" role="switch" aria-checked={r.waits} aria-label="New versions from {r.host} wait" onclick={() => waits(r)}></button><small>New versions wait</small></label>{/if}
    </span>
    <span class="st {tone}">{label}</span>
    {#if r.status === 'checked'}<button class="btn sm" disabled={busy} onclick={() => stop(r)}>Stop…</button>
    {:else if r.status === 'open' && r.can_be_checked}<button class="btn sm primary" disabled={busy} onclick={() => add([r])}>Check…</button>
    {:else if r.status === 'refused'}<button class="btn sm" onclick={() => allow(r)}>Allow…</button>
    {:else if r.allowed}<button class="btn sm" onclick={() => refuse(r)}>Refuse</button>{/if}
  </div>
{/snippet}

<div class="head"><div><h1>Repositories</h1><p class="lead">Servers besides the public registries, found in your projects and settings.</p></div></div>
{#if all.length > 1}<div class="bar"><Find label="Find a repository" bind:value={search} /></div>{/if}
{#if all.length && !found.length}<NoMatch what="repositories" clear={() => (search = '')} />{/if}
{#each GROUPS as [title, about, kinds] (title)}
  {@const some = found.filter((r) => kinds.includes(r.status))}
  {#if some.length}
    <section class="sec">
      <header><h3>{title} <span class="n">{some.length}</span></h3><span>{about}</span></header>
      <div class="card">
        {#if kinds.includes('open') && !search && open().length > 1}<div class="row"><span class="m"><b>Check all {open().length} at once</b><small>macOS then asks for your password once, and not for each</small></span><button class="btn sm primary" disabled={busy} onclick={() => add(open())}>Check all…</button></div>{/if}
        {#each some as r (r.id)}{@render entry(r)}{/each}
      </div>
    </section>
  {/if}
{/each}
{#if repositories.all && !all.length}<div class="card"><p class="empty">None found. Your projects use only the public registries.</p></div>{/if}

<style>
  .n { font-weight: 400; opacity: .6; }
  .entry { flex-wrap: wrap; row-gap: 8px; }
  .entry .m { min-width: min(260px, 100%); }
  .url { overflow-wrap: anywhere; white-space: normal; }
  .wait { display: inline-flex; align-items: center; gap: 8px; margin-top: 8px; }
</style>
