<script lang="ts">
  import { call, explain, type Setup } from '../../api';
  import { attempt } from '../attempt.svelte';
  import Choice from './Choice.svelte';

  let { s }: { s: Setup } = $props();
  const a = attempt();
  const why = $derived(!a.error ? '' : a.error === 'cancelled' ? 'Cancelled. Nothing was changed.' : `That didn’t work: ${explain(a.error)}. Try again.`);
</script>

<Choice title="The guardian command" text="Shows the state and explains blocks in your terminal. macOS asks for an administrator." on={s.command} busy={a.busy} {why}
  flip={() => a.run(() => call(s.command ? 'remove_command' : 'install_command'))} />
