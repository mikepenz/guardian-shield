import { app } from '../state.svelte';

// The first run is shown on a Mac that has nothing installed, and stays until its last step. Only the fact that it
// began is remembered. Which step it is at comes from the real state.
const KEY = 'first-run';
let over = $state(false);

export function starting() {
  const s = app.setup, fresh = !!s && !s.installed && !s.trusted;
  return fresh || (!over && localStorage.getItem(KEY) === 'open');
}
export function begin() {
  over = false;
  localStorage.setItem(KEY, 'open');
}
export function finish() {
  localStorage.removeItem(KEY);
  over = true;
}
