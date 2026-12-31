// Invented data for the preview build. ?commits=off, strict, named, empty, oldgit, nogit, conflict or old.
import type { CommitCheck, Commits } from '../api';

const now = Math.floor(Date.now() / 1000), H = 3600, D = 24 * H, base = '/Users/me/Development/';
const flag = new URLSearchParams(location.search).get('commits');
let on = flag !== 'off' && flag !== 'nogit' && flag !== 'conflict', strict = flag === 'strict', named = flag === 'named';
const lines = (more: boolean, byName: boolean) => ({ file: '/Users/me/.gitconfig', lines: [
  '# Guardian Shield commit check: start (stops commits that contain secrets)',
  '[hook "guardian-shield"]', '\tevent = pre-commit', `\tcommand = "f() { … commit-check${byName ? ' --named' : ''} … }; f"`,
  ...(more ? ['[hook "guardian-shield-strict"]', '\tevent = reference-transaction', '\tcommand = "f() { … commit-check refs … }; f"'] : []),
  '# Guardian Shield commit check: end'] });
const apple = { path: '/Library/Developer/CommandLineTools/usr/bin/git', version: '2.39.5 (Apple Git-154)', covered: false };
const brew = { path: '/opt/homebrew/bin/git', version: '2.56.1', covered: true };

// A few, for the preview. The app gets the whole list from the check.
const services = ['GitHub', 'AWS', 'OpenAI', 'Anthropic', 'Google', 'Slack', 'Telegram', 'Twilio', 'Mailgun'].map((name, i) => ({ name, stops: i < 6 }));

export const check = (): CommitCheck => ({
  on, strict, named, current: true, problem: flag === 'conflict' ? '/Users/me/.gitconfig ends in the middle of a setting.' : null,
  preview: lines(false, false), strict_preview: lines(true, named), named_preview: lines(strict, true),
  gits: flag === 'oldgit' ? [brew, apple] : flag === 'nogit' ? [apple] : [brew],
  services,
});
export const set = (to: { on: boolean; strict: boolean; named: boolean }) => { on = to.on; strict = to.on && to.strict; named = to.on && to.named; };

const data: Commits = flag === 'empty' || flag === 'off' ? { now, stopped: [], allowed: [], pinned: true } : {
  now,
  pinned: true,
  stopped: [
    { id: 'a1', repository: base + 'harbor-web', file: 'scripts/release.sh', line: 14, kind: 'GitHub token', hint: 'ghp_…7Qd2', at: now - H, note: '' },
    { id: 'a3', repository: base + 'harbor-web', file: '.github/workflows/ci.yml', line: 9, kind: 'unpinned action', hint: 'actions/checkout v4', at: now - 3 * H, note: '' },
    { id: 'a2', repository: base + 'ferry-api', file: 'src/test/resources/keys/test.pem', line: 1, kind: 'private key', hint: '', at: now - 2 * D, note: 'A key made for the tests. It opens nothing.' },
  ],
  allowed: [
    { id: 'b1', everywhere: false, repository: base + 'tide-cli', file: 'tests/fixtures.rs', kind: 'Stripe key', hint: 'sk_live_…0000', at: now - 9 * D },
    { id: 'b2', everywhere: true, repository: base + 'harbor-web', file: 'docs/setup.md', kind: 'npm token', hint: 'npm_…ab12', at: now - 20 * D },
  ],
};
export function commits(command: string, args: Record<string, any>): unknown {
  if (flag === 'old') throw 'unknown variant `commits`';
  if (command === 'commits') return { ...data, stopped: [...data.stopped], allowed: [...data.allowed] };
  const at = data.stopped.findIndex((s) => s.id === args.id);
  if (command === 'allow-secret' && at >= 0) data.allowed.unshift({ ...data.stopped[at], everywhere: args.everywhere });
  if (at >= 0) data.stopped.splice(at, 1);
  if (command === 'disallow-secret') data.allowed = data.allowed.filter((p) => p.id !== args.id);
  return { ok: true };
}
