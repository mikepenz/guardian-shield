<script lang="ts">
  // Opens Claude Code with a prompt filled in, which the person sends. Where that does not work, the prompt is copied.
  import { call } from './api';
  import Icon from './Icon.svelte';
  import { fail, toast } from './state.svelte';

  /** `repository` or `folder` say where Claude Code starts. */
  let { prompt, repository, folder, small = false }: { prompt: () => string; repository?: string; folder?: string; small?: boolean } = $props();
  const WHY: Record<string, string> = {
    'claude-missing': 'Claude Code could not be opened. Send any message in a claude session once, so that it takes links.',
    'claude-too-long': 'The prompt is too long for a link.',
  };
  async function send() {
    const text = prompt();
    try {
      await call('send_to_claude', { prompt: text, repository, folder });
      toast('Opened in Claude Code. Read the prompt, then press Return.', 6000);
    } catch (e) {
      try {
        await navigator.clipboard.writeText(text);
        toast(`${WHY[String(e)] ?? String(e)} The prompt is copied.`, 8000);
      } catch { fail(WHY[String(e)] ?? e); }
    }
  }
</script>

<button class="btn" class:sm={small} onclick={send}><Icon name="agents" size={small ? 14 : 15} />Send to Claude</button>
