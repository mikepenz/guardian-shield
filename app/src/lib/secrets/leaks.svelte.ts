// What the last look through the conversations found. As with files, it lives in memory until the app quits.
import { call, type Conversations, type Leak, type Removed } from '../api';
import { fail, toast } from '../state.svelte';
import { plural } from '../text';

export const session = $state({
  /** A person asked for a look since the app started. */
  looked: false,
  busy: false, error: '',
  /** When, in seconds. */
  at: 0,
});
let data = $state.raw<Conversations | null>(null), gone = $state.raw<Leak[]>([]);
export const found = () => data;
/** Taken out since the app started. Each still has to be replaced. */
export const removed = () => gone;

/** Takes a secret out of the conversations, and looks again. */
export async function remove(leak: Leak): Promise<void> {
  if (session.busy) return;
  session.busy = true;
  try {
    const done = await call<Removed>('remove_conversation_secret', { id: leak.id });
    if (done.left) fail(done.failed[0] ? `Not all of it could be removed: ${done.failed[0].why}` : 'Not all of it could be removed. Look at where it still is.');
    else {
      gone = [leak, ...gone];
      toast(`Overwritten in ${plural(done.files, 'file')}. Now replace it where it was issued.`, 8000);
    }
  } catch (e) {
    fail(e);
  }
  session.busy = false;
  await look();
}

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
