<script lang="ts">
  // Hands a task to Claude Code, as a file that a filled-in line names. Where that does not work, the task is copied.
  import { call } from './api';
  import Icon from './Icon.svelte';
  import { fail, toast } from './state.svelte';
  import { terminal } from './terminal';

  /** `repository` or `folder` say where Claude Code starts. */
  let { prompt, repository, folder, small = false }: { prompt: () => string; repository?: string; folder?: string; small?: boolean } = $props();
  const WHY: Record<string, string> = {
    'claude-missing': 'Claude Code could not be opened. Send any message in a claude session once, so that it takes links.',
    'claude-unwritten': 'The file for Claude could not be written.',
    'claude-not-installed': 'Claude Code was not found on this Mac.',
    'rex-failed': 'Rex could not be opened. Another choice is on the Agents screen.',
  };
  async function send() {
    const text = prompt();
    try {
      await call('send_to_claude', { task: text, repository, folder, terminal: terminal() });
      toast('Opened in Claude Code. Press Return there to let it read the task.', 6000);
    } catch (e) {
      try {
        await navigator.clipboard.writeText(text);
        toast(`${WHY[String(e)] ?? String(e)} The task is copied.`, 8000);
      } catch { fail(WHY[String(e)] ?? e); }
    }
  }
</script>

<button class="btn" class:sm={small} onclick={send}><Icon name="agents" size={small ? 14 : 15} />Send to Claude</button>
