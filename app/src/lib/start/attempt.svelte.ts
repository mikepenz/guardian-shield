import { inspect, refresh } from '../state.svelte';

/** One action of a step: whether it runs and why it failed. Afterwards the real state is read again. */
export function attempt() {
  let busy = $state(false), error = $state('');
  return {
    get busy() { return busy; },
    get error() { return error; },
    async run(action: () => unknown) {
      if (busy) return;
      busy = true;
      error = '';
      try { await action(); } catch (e) { error = String(e); }
      await Promise.all([inspect(), refresh()]);
      busy = false;
    },
  };
}
