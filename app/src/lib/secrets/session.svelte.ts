// What the last look found. It lives in memory until the app quits, so nothing about it is ever written down, and the
// next start begins with the explanation again.
import { call, type Secret, type Secrets } from '../api';
import { missing } from './list';
import * as store from './store';

export const session = $state({
  /** A person asked for a look since the app started. */
  looked: false,
  busy: false, error: '',
  /** When, in seconds. */
  at: 0,
});
let data = $state.raw<Secrets | null>(null), gone = $state.raw<Secret[]>([]);
export const found = () => data;
/** Found earlier, but not at the last look. */
export const lost = () => gone;
export const settle = (id: string) => { gone = gone.filter((s) => s.finding.id !== id); };

/** Reads the files. Tells whether that changed anything, or nothing if there is no earlier look to compare with. */
export async function look(): Promise<boolean | undefined> {
  if (session.busy) return;
  session.looked = session.busy = true;
  let changed: boolean | undefined;
  try {
    const next = await call<Secrets>('secrets');
    if (data) {
      changed = JSON.stringify(next) !== JSON.stringify(data);
      const hidden = store.hidden();
      gone = missing(gone, data, next).filter((s) => !hidden.includes(s.finding.id));
    }
    data = next;
    session.at = Date.now() / 1000;
    session.error = '';
  } catch (e) {
    // An old answer must not stay on screen as if it were current.
    data = null;
    gone = [];
    session.error = String(e);
  }
  session.busy = false;
  return changed;
}
