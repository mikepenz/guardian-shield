// Removing Guardian Shield, asked from Settings, or from the setup screen if the service doesn't run.
import { call } from '../api';
import { served } from '../mode/mode';
import { app, fail, inspect } from '../state.svelte';

/** What macOS did not let go of. */
export type Left = 'certificate' | 'extension' | 'login' | 'skill';
/** `null` as long as it is installed. */
export const removal = $state({ step: null as 'busy' | 'done' | null, left: [] as Left[] });

async function run() {
  removal.step = 'busy';
  try {
    removal.left = (await call<{ left: Left[] }>('uninstall')).left;
    removal.step = 'done';
  } catch (e) {
    removal.step = null;
    fail(e);
    await inspect();
  }
}
export const uninstall = () => (app.sheet = {
  title: 'Remove Guardian Shield?', bad: true, word: 'remove', button: 'Remove',
  text: `Packages will reach this Mac unchecked, malware included. The service, the network extension, ${served(app.setup) ? 'the server on this Mac' : 'the certificate'} and our lines in the settings of your tools go away. The history, your approvals, and the mirrors with their logins are deleted for good. macOS asks for the password of an administrator.`,
  done: run,
});
export const leave = () => call('leave').catch((e) => fail(e));
