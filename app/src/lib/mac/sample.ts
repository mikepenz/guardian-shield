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
