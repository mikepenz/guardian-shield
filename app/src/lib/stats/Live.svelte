<script lang="ts">
  // What comes through right now. The service keeps it in memory, so it is asked every second, and only while this is on screen.
  import { ask, type Live } from '../api';
  import { folder, size } from '../text';

  let live = $state.raw<Live | null>(null);
  $effect(() => {
    let current = true, busy = false;
    async function look() {
      if (busy || document.hidden) return;
      busy = true;
      try { const answer = await ask<Live>('live'); if (current) live = answer; } catch { /* The next second asks again. */ }
      busy = false;
    }
    void look();
    const timer = setInterval(look, 1000);
    return () => { current = false; clearInterval(timer); };
  });

  const MINUTE = 60;
  const n = (v: number) => v.toLocaleString('en-US');
  /** The last minute, second by second. */
  const bars = $derived((live?.seconds ?? []).slice(-MINUTE));
  const total = (s: { checked: number; waited: number; blocked: number }) => s.checked + s.waited + s.blocked;
  const sum = (k: 'checked' | 'waited' | 'blocked' | 'bytes') => bars.reduce((a, s) => a + s[k], 0);
  const peak = $derived(Math.max(3, ...bars.map(total)));
  const busy = $derived(bars.some((s) => total(s) > 0));
  const NAMES: Record<string, string> = { ok: 'Checked', warn: 'Checked', 'too-new': 'Had to wait', 'unknown-date': 'Had to wait', unsigned: 'Had to wait', 'other-signer': 'Had to wait' };
  const how = (result: string) => NAMES[result] ?? 'Blocked';
  const tone = (result: string) => (result === 'ok' || result === 'warn' ? '' : NAMES[result] ? 'held' : 'bad');
  const since = (at: number) => { const s = Math.max(0, (live?.now ?? at) - at); return s < 2 ? 'now' : s < 60 ? `${s} s ago` : `${Math.floor(s / 60)} min ago`; };
  const said = $derived(`${n(sum('checked'))} files checked in the last minute${sum('waited') ? `, ${n(sum('waited'))} had to wait` : ''}${sum('blocked') ? `, ${n(sum('blocked'))} blocked` : ''}`);
</script>

<section class="sec live">
  <header><h3>Right now</h3><span>The last minute</span></header>
  <div class="card pad">
    {#if live}
      <div class="pulse" role="img" aria-label={said}>
        {#each bars as s}<i class:held={s.waited > 0 && !s.blocked} class:bad={s.blocked > 0} style="height:{total(s) ? Math.max(6, (total(s) / peak) * 100) : 0}%"></i>{/each}
      </div>
      <div class="figs now">
        <div><b>{n(sum('checked'))}</b><small>files checked</small></div>
        <div><b>{sum('bytes') ? size(sum('bytes')) : '–'}</b><small>came through</small></div>
        <div><b>{n(sum('waited'))}</b><small>had to wait</small></div>
        <div><b>{n(sum('blocked'))}</b><small>blocked</small></div>
      </div>
    {:else}
      <div class="pulse" aria-hidden="true"></div>
    {/if}
  </div>
  {#if live?.recent.length}
    <div class="card feed" aria-live="off">
      {#each live.recent.slice(0, 5) as r (r.n)}
        <div class="row fresh">
          <span class="eco">{r.ecosystem}</span>
          <span class="m"><b>{r.package} <span class="tag">{r.version}</span></b><small>{r.project ? folder(r.project) : 'No project known'}{r.tool ? `, ${r.tool}` : ''}{r.bytes > 0 ? `, ${size(r.bytes)}` : ''}</small></span>
          <span class="st {tone(r.result)}">{how(r.result)}</span>
          <span class="when">{since(r.at)}</span>
        </div>
      {/each}
    </div>
  {:else if live && !busy}
    <p class="key">Nothing is coming through at the moment. Downloads show up here as they happen.</p>
  {/if}
</section>
