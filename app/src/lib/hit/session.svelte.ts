// Nothing is read until a person asks. What is found stays until the app quits.
import { call } from '../api';
import { app, refresh } from '../state.svelte';
import type { Answer } from './hit';

export const session = $state({ answer: null as Answer | null, busy: false, error: '', said: false });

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

// Only which steps a person ticked is kept, for one incident.
const KEY = 'hit-done';
export function ticked(incident: number): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    const { id, steps } = (kept ?? {}) as { id?: unknown; steps?: unknown };
    return id === incident && Array.isArray(steps) ? steps.filter((s) => typeof s === 'string') : [];
  } catch { return []; }
}
export function keep(incident: number, steps: string[]) {
  try { localStorage.setItem(KEY, JSON.stringify({ id: incident, steps })); } catch {}
}
