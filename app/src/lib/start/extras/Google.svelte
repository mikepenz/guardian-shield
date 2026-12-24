<script lang="ts">
  import { ask, type Settings, type Setup } from '../../api';
  import { act, app, fail, trust } from '../../state.svelte';
  import Choice from './Choice.svelte';

  let { s }: { s: Setup } = $props();
  // Google publishes these itself, and only its own repository serves them.
  const GOOGLE = ['androidx.*', 'com.google.*'];
  let trusted = $state<Settings['trusted']>([]);
  const load = () => ask<Settings>('settings').then((a) => (trusted = a.trusted)).catch((e) => fail(e));
  const gradle = $derived(s.tools.some((t) => t.name === 'Gradle'));
  $effect(() => { void app.version; void load(); });
  const on = $derived(GOOGLE.every((g) => trusted.some((t) => t.ecosystem === 'maven' && t.pattern === g)));
  async function flip() {
    if (!on) return trust('maven', 'Google', GOOGLE, load);
    for (const pattern of GOOGLE) if (!(await act('Google’s new versions wait again', 'untrust', { ecosystem: 'maven', pattern }))) break;
    await load();
  }
</script>

{#if gradle}<Choice title="Trust Google’s Android libraries" text="New versions of androidx.* and com.google.* come through at once, without the 7-day wait." {on} {flip} />{/if}
