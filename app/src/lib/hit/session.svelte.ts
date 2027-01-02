// Nothing is read until a person asks. What is found stays until the app quits.
import { call } from '../api';
import { app, refresh } from '../state.svelte';
import type { Answer, Reach } from './hit';

export const session = $state({ answer: null as Answer | null, busy: false, error: '', said: false, reach: null as Reach | null, listing: false, unlisted: '' });

/** Lists what was within reach. It reads the same files as the Secrets screen. */
export async function list() {
  if (session.listing) return;
  session.listing = true;
  try {
    session.reach = await call<Reach>('within_reach');
    session.unlisted = '';
  } catch (e) {
    session.unlisted = String(e);
  }
  session.listing = false;
}

export async function check(said = false) {
  if (session.busy) return;
  session.busy = true;
  session.said ||= said;
  const incident = app.data?.incident;
  const before = !!incident?.causes.some((c) => c.kind === 'said');
  try {
    session.answer = await call<Answer>('am_i_hit', { ran: !!incident || session.said, said: session.said || before });
    session.error = '';
  } catch (e) {
    session.error = String(e);
  }
  session.busy = false;
  await refresh();
}

// Only which boxes a person ticked is kept, for one incident. Ids say nothing about a secret.
export type List = 'hit-done' | 'hit-replaced';
export function ticked(list: List, incident: number): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(list) ?? 'null');
    const { id, done } = (kept ?? {}) as { id?: unknown; done?: unknown };
    return id === incident && Array.isArray(done) ? done.filter((d) => typeof d === 'string') : [];
  } catch { return []; }
}
export function keep(list: List, incident: number, done: string[]) {
  try { localStorage.setItem(list, JSON.stringify({ id: incident, done })); } catch {}
}
