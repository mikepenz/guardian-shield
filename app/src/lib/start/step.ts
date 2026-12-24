import type { Component } from 'svelte';
import type { Setup } from '../api';

/** What a step of the first run says about itself. The sequence only knows a list of these. */
export interface Step {
  id: string;
  name: string;
  /** Whether the real state says that nothing is left to do here. */
  done: (s: Setup) => boolean;
  /** Can be left for later. Protection doesn't need it. */
  later?: boolean;
}
/** What every step gets: the real state, the way on, and "Not now" if it can be left for later. */
export interface Props { s: Setup; next: () => void; later?: () => void }
export type Listed = Step & { view: Component<Props> };
