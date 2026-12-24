import type { Setup } from '../api';
import { app } from '../state.svelte';
import { home } from '../text';

/** Shows every line that would be added, and changes the files only after a yes. */
export const connect = (tools: Setup['tools'], apply: () => unknown) => (app.sheet = {
  title: 'Change these files?', text: 'Only these lines are added, between two marks. Everything else in the files stays as it is, and the lines can be removed again.',
  lines: tools.filter((t) => t.state === 'change').map((t) => ({ file: home(t.file), add: t.lines })), button: 'Change files', done: apply,
});
