// What the last look through the conversations found. As with files, it lives in memory until the app quits.
import { call, type Conversations } from '../api';

export const session = $state({
  /** A person asked for a look since the app started. */
  looked: false,
  busy: false, error: '',
  /** When, in seconds. */
  at: 0,
});
let data = $state.raw<Conversations | null>(null);
export const found = () => data;

export async function look(): Promise<void> {
  if (session.busy) return;
  session.looked = session.busy = true;
  try {
    data = await call<Conversations>('conversation_secrets');
    session.at = Date.now() / 1000;
    session.error = '';
  } catch (e) {
    // An old answer must not stay on screen as if it were current.
    data = null;
    session.error = String(e);
  }
  session.busy = false;
}
