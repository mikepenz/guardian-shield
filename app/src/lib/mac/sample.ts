// Invented answers for the preview build: mixed, or ?state=mac-good, mac-unknown, mac-old (a service without this).
import type { Finding } from '../api';

const SUDO = 'Remove the rules with NOPASSWD or !authenticate from the settings of sudo.';
const check = (id: string, title: string, why: string) => (state: Finding['state'], text: string, fix = ''): Finding => ({ id, title, why, state, text, fix });
const password = check('sudo-password', 'Password for administrator rights', 'With administrator rights, an agent or a bad package can turn off every protection of this Mac.');
const time = check('sudo-time', 'How long administrator rights last', 'After you confirm once, sudo asks nobody for a while. An agent in the same terminal can use that time.');
const terminal = check('sudo-terminal', 'Administrator rights in other windows', 'Otherwise your password in one window also counts for an agent in another.');
const touch = check('sudo-touch-id', 'Touch ID for administrator rights', 'A password can be read or passed on. A fingerprint needs you at the Mac.');

const short = () => time('good', 'sudo asks again after 5 minutes.'), apart = () => terminal('good', 'Confirming in one window doesn’t count for the others.');
const denied = 'This could not be checked: Permission denied (os error 13)';

export function posture(state: string | null): Finding[] {
  if (state === 'mac-old') throw 'unknown variant `posture`';
  if (state === 'mac-good') return [password('good', 'sudo always asks before it gives them.'), short(), apart(), touch('good', 'sudo asks for your fingerprint.')];
  if (state === 'mac-unknown') return [password('unknown', denied), time('unknown', denied), terminal('unknown', denied), touch('good', 'sudo asks for your fingerprint.')];
  return [password('bad', 'Any program you start can become administrator without asking you.', SUDO), short(), apart(),
    touch('weak', 'sudo asks for the password only.', 'Add the line “auth sufficient pam_tid.so” to /etc/pam.d/sudo_local.')];
}

const CHANGES: Record<string, Finding['changes']> = { 'tools-npm-age': [{ file: '~/.npmrc', remove: ['min-release-age=0'], add: ['min-release-age=7'] }], 'tools-cargo-age': [{ file: '~/.cargo/config.toml [registry]', remove: [], add: ['global-min-publish-age = "7 days"'] }] };
const fixed = new Set<string>();
export const fix = (id: string) => { fixed.add(id); return checks(null).find((f) => f.id === id); };

/** What the app finds out on its own. */
export function checks(state: string | null): Finding[] {
  const all = [
    check('mac-disk', 'Disk encryption', 'Without it, whoever has your Mac can read everything on it, also without your password.')('good', 'FileVault is on.'),
    check('mac-system', 'Protection of macOS itself', 'It keeps programs from changing macOS, even with administrator rights.')('good', 'System Integrity Protection is on.'),
    check('mac-updates', 'Security updates', 'Known holes in macOS are used soon after an update tells about them.')('good', 'macOS installs updates by itself.'),
  ];
  const lock = check('mac-lock', 'Screen lock', 'Whoever sits down at an unlocked Mac can do everything that you can.');
  const firewall = check('mac-firewall', 'Firewall', 'Development servers often accept connections from the whole network, for example in a café.');
  const wait = 'Most harmful versions are removed within days, so waiting keeps them away even if Guardian Shield is off. The tool then also holds back a new version that you allow early.';
  const age = (id: string, name: string, fix: string) => check(`tools-${id}-age`, `New versions with ${name}`, wait)('weak', `${name} installs versions as soon as they are published.`, fix);
  const connection = check('tools-npm-connection', 'Connection of npm', 'Without an encrypted and verified connection, someone on the network can swap the packages you download.');
  const tools = [
    check('tools-npm-version', 'Version of npm', 'Before version 12, npm runs the install scripts of every dependency without asking.')('good', 'npm 12 runs install scripts of dependencies only after you approve them.'),
    check('tools-gradle-verification', 'Dependency verification of Gradle', 'In projects that record checksums, verification stops a dependency whose file was swapped.')('good', 'Nothing of yours turns off the verification that a project asks for.'),
  ];
  all.push(...tools);
  if (state !== 'mac-good') all.push(connection('bad', 'npm gets packages without encryption from npm.example.com.', 'Change http:// to https:// in the registry lines of ~/.npmrc or the global npmrc.'), age('npm', 'npm', 'Add the line min-release-age=7 to ~/.npmrc. It needs npm 11.10 or newer.'), age('bun', 'Bun', 'In ~/.bunfig.toml, add minimumReleaseAge = 604800 under [install]. It needs Bun 1.3 or newer.'));
  // The app can fix these.
  for (const f of all) if (f.id in CHANGES) Object.assign(f, fixed.has(f.id) ? { state: 'good', text: f.text.replace('versions as soon as they are published', 'a version only 7 days after it is published'), fix: '' } : { changes: CHANGES[f.id] });
  return state === 'mac-good' ? [...all, lock('good', 'The password is needed soon after the display turns off.'), firewall('good', 'The firewall is on.')]
    : [...all, { ...lock('weak', 'The password is needed only 5 minutes after the display turns off.', 'In Lock Screen, require the password right after the display turns off, or after one minute at most.'), pane: true }, { ...firewall('weak', 'The firewall is off.', 'Turn on the firewall in System Settings, under Network.'), pane: true }];
}
