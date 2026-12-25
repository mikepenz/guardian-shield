<script lang="ts">
  import { tick } from 'svelte';
  import type { Details } from '../api';
  import Icon from '../Icon.svelte';
  import { act, app, link } from '../state.svelte';
  import { date, names } from '../text';

  /** A version that stands for other code than when this Mac first saw it. */
  let { d }: { d: Details } = $props();
  const open = $derived(d.moved!.open);
  const short = (s: string) => s.slice(0, 7);
  const reason = $derived(d.moved!.sights.find((s) => s.fine)?.fine);
  let asking = $state(false), why = $state('');
  let box: HTMLElement | undefined = $state();
  const mark = (reason: string | null) => act(reason ? 'Marked as fine' : 'You are warned about it again', 'moved-fine',
    { ecosystem: d.ecosystem, package: d.package, version: d.version, stands_for: d.moved!.sights.slice(1).map((s) => s.stands_for), reason });
  async function save() {
    if (why.trim() && (await mark(why.trim()))) { asking = false; why = ''; }
  }
  async function cancel() {
    asking = false;
    await tick();
    box!.querySelector<HTMLElement>('[data-ask]')?.focus();
  }
  const first = (node: HTMLElement) => node.focus();
  /** Closes the question, if one is open. */
  export function dismiss() {
    if (!asking) return false;
    void cancel();
    return true;
  }
</script>

<section class:open aria-label={open ? 'This version moved' : 'This version moved, which was marked as fine'} bind:this={box}>
  <div class="say">
    <span class="mark"><Icon name="warn" size={20} /></span>
    <div>
      <h3>This version moved</h3>
      <p>{d.version} should always be the same code, but lockfiles on this Mac pin it to different commits.</p>
    </div>
  </div>
  <ol>
    {#each d.moved!.sights as s, i (s.stands_for)}
      <li>
        <span class="m"><b class="num" title={s.stands_for}>{short(s.stands_for)}</b> <small>{i ? 'seen since' : 'first seen'} {date(s.seen)}</small>
          <small class="where">{s.projects.length ? names(s.projects) : 'In a project that is gone'}</small></span>
        {#if s.compare}<button class="btn sm" onclick={() => link(s.compare!)}><Icon name="open" size={13} />What changed<span class="vh"> up to {short(s.stands_for)}</span></button>{/if}
      </li>
    {/each}
  </ol>
  {#if open}
    <p class="next">Do not update to this version until its authors explain the change. Lockfiles cannot tell which commit is the right one.</p>
    {#if asking}
      <form onsubmit={(e) => { e.preventDefault(); void save(); }}>
        <input type="text" maxlength="200" aria-label="Why is it fine?" placeholder="Why is it fine?" autocomplete="off" bind:value={why} use:first />
        <button class="btn sm primary" disabled={!why.trim()}>It’s fine</button>
        <button type="button" class="btn sm ghost" onclick={cancel}>Cancel</button>
      </form>
    {:else}
      <div><button class="btn sm" data-ask onclick={() => (asking = true)} disabled={!!app.sheet}>It’s fine…</button></div>
    {/if}
  {:else}
    <p class="next">Marked as fine: {reason}</p>
    <div><button class="btn sm" data-ask onclick={() => mark(null)}>Undo</button></div>
  {/if}
</section>

<style>
  section { display: grid; gap: 10px; }
  .say { display: flex; align-items: center; gap: 12px; }
  .say > div { min-width: 0; }
  .mark { display: grid; place-items: center; flex: none; width: 38px; height: 38px; border-radius: 11px; background: color-mix(in srgb, var(--text) 8%, transparent); color: var(--text-2); }
  .open .mark { background: var(--warn-soft); color: var(--warn); }
  h3 { font-size: 15px; line-height: 1.3; }
  .say p, .next { color: var(--text-2); font-size: 13px; text-wrap: pretty; overflow-wrap: anywhere; }
  .open .next { color: var(--text); }
  ol { list-style: none; border: 1px solid var(--line-2); border-radius: var(--r-m); }
  li { display: flex; align-items: center; gap: 10px; padding: 8px 12px; }
  li + li { border-top: 1px solid var(--line-2); }
  .m { flex: 1; min-width: 0; }
  b { font-weight: 600; }
  small { color: var(--text-2); font-size: 12.5px; }
  .where { display: block; overflow-wrap: anywhere; }
  form { display: flex; flex-wrap: wrap; gap: 8px; }
  input { flex: 1; min-width: 180px; height: 32px; padding: 0 10px; border: 1px solid var(--line-2); border-radius: 8px; background: var(--surface); }
</style>
