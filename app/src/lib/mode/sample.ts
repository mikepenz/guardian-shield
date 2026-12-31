// Invented answers about how downloads are checked, for the preview build. ?mode=local, ?mode=plain or ?mode=certificate (the
// usual one) chooses where the preview starts, and the switch works. ?taken has another program hold the port, and
// ?fail=mode makes the switch fail. The steps repeat the ones of `guardian service mode` and of the app.
import type { Direct, Mode, ModePlan } from '../api';

const q = new URLSearchParams(location.search);
const PORT = 23456;
let mode: Mode = ({ local: 'local', plain: 'local-plain' } as Record<string, Mode>)[q.get('mode') ?? ''] ?? 'certificate';

const WARNING = 'WARNING: without HTTPS, tools cannot tell who answers. Whatever gets the port while the service is gone can hand them any package.';
const WITHOUT = [
  'start a server for npm, pip, Cargo, Maven and Gradle on this Mac only, on a port that is kept',
  'no longer let macOS trust our certificate',
  'send your npm, pip, Cargo, Maven and Gradle (without HTTPS also Go) to that server, and close their own connections to the registries',
  'close the connections of other tools to registries until you let them download directly',
  'stop checking repositories that you added',
];
const WITH = [
  'let macOS trust our certificate again, which can only vouch for package registries',
  'take back what sends tools to the server on this Mac, for everyone, and stop it',
];
const PLANS: Record<Mode, ModePlan> = {
  certificate: { mode: 'certificate', steps: [...WITH, 'change the settings of your tools, so they accept the certificate again'], warning: null },
  local: { mode: 'local', steps: [...WITHOUT, 'change the settings of your tools, so they ask the server and trust its certificate'], warning: null },
  'local-plain': { mode: 'local-plain', steps: [...WITHOUT, 'change the settings of your tools, so they ask the server'], warning: WARNING },
};

const direct: Direct[] = [['npm', 'npm', true], ['pypi', 'Python', true], ['cargo', 'Cargo', true], ['maven', 'Gradle', false], ['homebrew', 'Homebrew', false], ['rubygems', 'Ruby', false]]
  .map(([ecosystem, name, served]) => ({ ecosystem: ecosystem as string, name: name as string, on: false, served: served as boolean }));
if (q.get('direct') === 'some') direct[3].on = direct[4].on = true;

export const served = () => mode !== 'certificate';
/** What the state of the setup says about it. */
export const setup = () => ({ mode, address: served() ? `${mode === 'local' ? 'https' : 'http'}://127.0.0.1:${PORT}` : null });
/** What the overview says about it. */
export const status = () => ({ tools_ask: setup().address, port_taken: served() && q.has('taken') });
export const directKinds = () => direct.map((d) => ({ ...d }));
/** The tools that go to the server, which only exist while it is there. */
export const serverTools = (state: string) => served() ? ['npm', 'pip', 'Cargo'].map((name) => ({ name, file: `/Users/me/${{ npm: '.npmrc', pip: '.config/pip/pip.conf', Cargo: '.cargo/config.toml' }[name]}`, lines: [], state, why: '', server: true })) : [];

/** Undefined for what the rest of the sample data answers. */
export function answer(name: string, args: Record<string, any>): unknown {
  if (name === 'mode_plan') {
    const plan = PLANS[args.to as Mode];
    // Between the two ways of serving, the server stays where it is.
    return served() && args.to !== 'certificate' ? { ...plan, steps: [args.to === 'local-plain' ? 'serve without encryption, on the same port' : 'serve with https again, on the same port, with a certificate that only your tools are told about', plan.steps[plan.steps.length - 1]] } : plan;
  }
  if (name === 'mode_switch') {
    if (q.get('fail') === 'mode') throw 'The mode did not change. Update the background service, then try again.';
    if (args.to === mode) throw 'Downloads are checked this way already.';
    if (PLANS[args.to as Mode].warning && !args.understood) throw 'Say that you understand the warning first.';
    mode = args.to;
    return null;
  }
  if (name === 'ask' && args.command.command === 'set' && String(args.command.key).startsWith('direct:')) {
    const kind = direct.find((d) => `direct:${d.ecosystem}` === args.command.key);
    if (kind) kind.on = args.command.value !== 0;
    return { ok: true };
  }
}
