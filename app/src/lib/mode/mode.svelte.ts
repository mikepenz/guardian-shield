import { call, type Mode, type ModePlan } from '../api';
import { app, fail, inspect, refresh, toast } from '../state.svelte';
import { where } from './mode';

/** Whether a switch is under way. macOS shows its window until a person answers, and it must not be asked twice. */
export const switching = $state({ busy: false });

const WORDS: Record<Mode, { title: string; button: string; done: string }> = {
  local: { title: 'Use a server on this Mac?', button: 'Switch', done: 'Your tools ask the server on this Mac now' },
  'local-plain': { title: 'Turn off https?', button: 'Turn off https', done: 'Your tools ask the server on this Mac, without https' },
  certificate: { title: 'Go back to the certificate?', button: 'Switch back', done: 'macOS trusts the certificate again' },
};

/** Asks the service for what the switch does, shows it, and switches only after a yes. The way that loosens more asks for words. */
/** `install`: the service is not on this Mac yet, so it goes there first, without macOS trusting a certificate of ours. */
export async function switchTo(to: Mode, install = false) {
  if (switching.busy) return;
  let plan: ModePlan;
  try { plan = await call<ModePlan>('mode_plan', { to }); } catch (e) { return fail(e); }
  const w = WORDS[to];
  app.sheet = {
    title: w.title, button: w.button, steps: plan.steps,
    text: plan.warning ?? (to === 'certificate' ? 'macOS asks for your password. Downloads fail for a few seconds. This happens:' : `macOS asks for your password${install ? ' twice, to install the service and to switch' : ', and downloads fail for a few seconds'}. Some things stop working, as listed under the choice. This happens:`),
    ...(plan.warning ? { bad: true, word: 'no https' } : {}),
    done: () => run(to, !!plan.warning, w.done, install),
  };
}

async function run(to: Mode, understood: boolean, done: string, install: boolean) {
  switching.busy = true;
  try {
    if (install) await call('install_service', { trust: false });
    await call('mode_switch', { to, understood });
    await inspect();
    toast(`${done}${app.setup?.address ? `: ${where(app.setup.address)}` : ''}. Open a new terminal.`, 6000);
  } catch (e) { fail(e); await inspect(); }
  switching.busy = false;
  await refresh();
}
