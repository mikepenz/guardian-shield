<script lang="ts">
  import { call, type Repository } from '../api';
  import { act, app, fail, refresh, toast } from '../state.svelte';
  import { names, plural } from '../text';
  import { open, repositories } from './known.svelte';

  const all = $derived(repositories.all ?? []);
  let busy = $state(false);
  let section = $state<HTMLElement>();
  $effect(() => { void app.version; void repositories.load(); });
  // Seen is what was really on the screen, not what waits further down.
  $effect(() => {
    if (!section || !all.length) return;
    const watch = new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) repositories.see(); }, { threshold: 0.3 });
    watch.observe(section);
    return () => watch.disconnect();
  });
  $effect(() => { if (section && app.chosen === 'repositories') section.scrollIntoView({ block: 'start' }); });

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
</script>

{#if all.length}
  <section class="sec" bind:this={section}>
    <header><h3>Repositories</h3><span>Found in your projects and settings</span></header>
    <div class="card">
      {#each all as r (r.id)}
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
      {/each}
      {#if open().length > 1}<div class="row"><span class="m"><small>One password for all of them</small></span><button class="btn sm primary" disabled={busy} onclick={() => add(open())}>Check all {open().length}…</button></div>{/if}
    </div>
  </section>
{/if}

<style>
  .entry { flex-wrap: wrap; row-gap: 8px; }
  .entry .m { min-width: min(260px, 100%); }
  .url { overflow-wrap: anywhere; white-space: normal; }
  .wait { display: inline-flex; align-items: center; gap: 8px; margin-top: 8px; }
</style>
