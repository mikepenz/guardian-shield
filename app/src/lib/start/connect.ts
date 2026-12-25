import type { Setup } from '../api';
import { app } from '../state.svelte';
import { home } from '../text';

/** Shows every line that would be added, and changes the files only after a yes. */
export function connect(tools: Setup['tools'], apply: () => unknown) {
  const lines = tools.filter((t) => t.state === 'change').map((t) => ({ file: home(t.file), add: t.lines }));
  const one = lines.length === 1;
  app.sheet = {
    title: one ? 'Change this file?' : 'Change these files?', lines, button: one ? 'Change file' : 'Change files', done: apply,
    text: `Only these lines are added, between two marks. Everything else in the ${one ? 'file stays as it is' : 'files stay as they are'}, and the lines can be removed again.`,
  };
}
