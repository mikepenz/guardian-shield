<script lang="ts">
  import { call, explain } from '../../api';
  import { fail } from '../../state.svelte';
  import { attempt } from '../attempt.svelte';
  import Choice from './Choice.svelte';

  interface Place { agent: string; state: 'ready' | 'old' | 'missing' }
  let places = $state<Place[]>([]);
  const a = attempt();
  const load = () => call<Place[]>('skill_state').then((p) => (places = p)).catch((e) => fail(e));
  void load();
  const on = $derived(places.every((p) => p.state === 'ready'));
  const names = $derived(new Intl.ListFormat('en-US').format(places.map((p) => p.agent)));
  const flip = () => a.run(async () => { try { await call(on ? 'skill_remove' : 'skill_install'); } finally { await load(); } });
</script>

{#if places.length}<Choice title="Teach your coding agents" text="{names} learn{places.length === 1 ? 's' : ''} what to do when a download is refused. Only you can approve." {on} busy={a.busy} why={a.error ? `That didn’t work: ${explain(a.error)}. Try again.` : ''} {flip} />{/if}
