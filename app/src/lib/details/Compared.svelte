<script lang="ts">
  import type { Details } from '../api';
  import Icon from '../Icon.svelte';

  /** A download that did not pass through us: it can only be compared afterwards. */
  let { d }: { d: Details } = $props();
  const [title, text, look, icon] = $derived(({
    matches: ['The file matches', `It is the one ${d.name} lists for this version.`, 'ok', 'shieldok'],
    differs: ['The file differs', `It is not the one ${d.name} lists for this version. The maker may have replaced it, or it was changed on this Mac.`, 'held', 'warn'],
    'no-checksum': ['Not checkable', `${d.name} lists no checksum for this version, so there is nothing to compare the file with.`, 'plain', 'warn'],
    unchecked: ['Not compared', `There is nothing to compare yet: the file, or ${d.name}’s listing of this version, is missing.`, 'plain', 'warn'],
  } as const)[d.check ?? 'unchecked']);
</script>

<section class="{look}" aria-label="Summary">
  <div class="say">
    <span class="mark"><Icon name={icon} size={20} /></span>
    <div><h3>{title}</h3><p>{text}</p></div>
  </div>
  <p class="next">This comes from its maker’s server, not through Guardian Shield. So it is never blocked or made to wait, and no reports of known problems cover it.{d.check === 'differs' ? ` ${d.name} compares the file itself before it installs.` : ''}</p>
</section>

<style>
  section { display: grid; gap: 10px; }
  .say { display: flex; align-items: center; gap: 12px; }
  .say > div { min-width: 0; }
  .mark { display: grid; place-items: center; flex: none; width: 38px; height: 38px; border-radius: 11px; background: color-mix(in srgb, var(--text) 8%, transparent); color: var(--text-2); }
  .ok .mark { background: var(--ok-soft); color: var(--ok); }
  .held .mark { background: var(--warn-soft); color: var(--warn); }
  h3 { font-size: 15px; line-height: 1.3; }
  .say p, .next { color: var(--text-2); font-size: 13px; text-wrap: pretty; overflow-wrap: anywhere; }
</style>
