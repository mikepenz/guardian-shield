<script lang="ts">
  import { call, explain, type Setup } from '../../api';
  import { attempt } from '../attempt.svelte';
  import Choice from './Choice.svelte';

  let { s }: { s: Setup } = $props();
  const a = attempt();
</script>

<Choice title="Open at login" text="Starts quietly in the menu bar and tells you when something waits. Protection runs either way." on={s.login} busy={a.busy}
  why={a.error ? `That didn’t work: ${explain(a.error)}. Try again.` : ''} flip={() => a.run(() => call('login', { on: !s.login }))} />
