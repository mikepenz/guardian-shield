// Invented findings for the preview build: seven mixed ones, or ?state=secrets-many, -one, -none, -unread, -error,
// -moved (the first one is gone at the second look) and -slow (the answer takes a minute).
import type { Conversations, Leak, Removed, Secret, SecretFinding, SecretStep, Secrets, Vault } from '../api';

const HOME = '/Users/me', PROJECTS = `${HOME}/Development/`;

function steps(f: SecretFinding, vault: Vault): SecretStep[] {
  const one = vault === 'onepassword';
  const item = f.key.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'key';
  const reference = one ? `op://Private/${item}/password` : `pass://Personal/${item}/password`;
  const say = (text: string, copy: string | null = null) => ({ text, copy });
  const name = f.file.split('/').pop()!;
  return [
    say(`Do these steps yourself, and never paste the secret into a chat with an agent. You need ${one ? 'the 1Password app and its command line tool `op`' : 'Proton Pass and its command line tool `pass-cli`'}, signed in.`),
    ...(f.others_can_read ? [say('Other accounts on this Mac can read the file. Close it to them.', `chmod 600 '${f.file}'`)] : []),
    say(`In the ${one ? '1Password' : 'Proton Pass'} app, make a ${one ? 'Password' : 'login'} item named ${item} in your ${one ? 'Private' : 'Personal'} vault, and put the secret from the file into its password field. If your vault has another name, use that name in the references below.`),
    say('In the file, replace the value with a reference to the item.', `${/^\w+$/.test(f.key) ? f.key : 'TOKEN'}="${reference}"`),
    say('Start what needs the secret through the password manager.', one ? `op run --env-file="${name}" -- YOUR_COMMAND` : `pass-cli run --env-file "${name}" -- YOUR_COMMAND`),
    say('Replace the secret, because it has been lying around in plain text. Where it was issued, make a new one, put it into the item and revoke the old one. If this Mac may have run malware, remove that first if you can: some malware reacts to a revoked token by destroying files.'),
  ];
}

function found(source: string, title: string, file: string, line: number, key: string, kind: SecretFinding['kind'], severity: SecretFinding['severity'], hint = '…', others_can_read = false, in_project = false): Secret {
  const finding: SecretFinding = { id: `${source}-${file}-${key}`, source, title: `${title} ${kind === 'private-key' ? 'private key without a passphrase' : kind.replace('-', ' ')}`, file: `${HOME}/${file}`, line, key, kind, hint, severity, others_can_read, in_project };
  return { finding, plan: { onepassword: steps(finding, 'onepassword'), protonpass: steps(finding, 'protonpass') } };
}
const env = (project: string, file: string, line: number, key: string, kind: SecretFinding['kind'], severity: SecretFinding['severity'], hint = '…', others = false) =>
  found('dotenv', '.env file', `${PROJECTS.slice(HOME.length + 1)}${project}/${file}`, line, key, kind, severity, hint, others, true);

const MIXED = [
  found('npm', 'npm', '.npmrc', 1, '//registry.npmjs.org/:_authToken', 'token', 'critical', 'npm_…', true),
  found('aws', 'AWS', '.aws/credentials', 3, 'default.aws_secret_access_key', 'access-key', 'high'),
  found('ssh', 'SSH', '.ssh/id_ed25519', 1, 'private key', 'private-key', 'high'),
  found('shell', 'Shell profile', '.zshrc', 42, 'GITHUB_TOKEN', 'token', 'high', 'ghp_…'),
  found('gradle', 'Gradle', '.gradle/gradle.properties', 7, 'signingPassword', 'password', 'medium'),
  env('harbor-web', '.env.local', 3, 'STRIPE_SECRET_KEY', 'secret', 'medium', 'sk_test_…'),
  env('harbor-web', '.env', 8, 'DATABASE_URL', 'password', 'high', '…', true),
];

function many(): Secret[] {
  const projects = ['harbor-web', 'ferry-api', 'tide-cli', 'lantern-android', 'survey-notebooks', 'quarry-docs', 'moss-dashboard', 'orchard-bot', 'compass-api/services/billing', 'paper-boat', 'signal-fire', 'weather-vane'];
  const keys: [string, SecretFinding['kind'], SecretFinding['severity'], string][] = [['DATABASE_PASSWORD', 'password', 'medium', '…'], ['API_TOKEN', 'token', 'high', '…'], ['SESSION_SECRET', 'secret', 'medium', '…'], ['SLACK_BOT_TOKEN', 'token', 'high', 'xoxb-…'], ['SMTP_PASSWORD', 'password', 'medium', '…'], ['WEBHOOK_SECRET', 'secret', 'medium', '…']];
  return [...MIXED.slice(0, 5), found('pypi', 'PyPI', '.pypirc', 4, 'pypi.password', 'token', 'critical', 'pypi-…', true),
    ...Array.from({ length: 54 }, (_, i) => {
      const [key, kind, severity, hint] = keys[Math.floor(i / 12)];
      return env(projects[i % 12], i % 5 ? '.env' : '.env.production', 2 + Math.floor(i / 12), key, kind, i === 13 ? 'critical' : severity, hint, i === 13);
    })];
}

let looks = 0;
export function secrets(state: string | null): Secrets | Promise<Secrets> {
  if (state === 'secrets-error') throw 'the home folder could not be read';
  const unread = state === 'secrets-unread' ? [{ file: `${HOME}/.docker/config.json`, why: 'Not valid JSON.' }, { file: `${PROJECTS}ferry-api/fixtures`, why: 'Permission denied (os error 13)' }] : [];
  const findings = state === 'secrets-many' ? many() : state === 'secrets-one' ? [MIXED[0]] : state === 'secrets-none' ? []
    : state === 'secrets-unread' ? MIXED.slice(3, 5) : state === 'secrets-moved' && looks++ ? MIXED.slice(1) : MIXED;
  const answer = { findings, unread, projects: state === 'secrets-many' ? 12 : 4 };
  return state === 'secrets-slow' ? new Promise((r) => setTimeout(() => r(answer), 60_000)) : answer;
}

const leak = (id: string, title: string, kind: SecretFinding['kind'], severity: SecretFinding['severity'], hint: string, conversations: number, times: number, still_in: Leak['still_in'] = null): Leak => ({
  id, title, kind, hint, severity, conversations, times, still_in,
  spots: Array.from({ length: Math.min(conversations, 3) }, (_, i) => ({ agent: 'Claude Code', file: `${HOME}/.claude/projects/-Users-me-Development-harbor-web/5f0c2a9e-${i}.jsonl`, line: 41 + i * 7, folder: `${PROJECTS}harbor-web`, day: `2026-12-${28 - i * 5}` })),
});

const taken = new Set<string>();
export function removeLeak(id: string): Removed {
  taken.add(id);
  return { places: 6, files: 3, failed: [], left: false };
}

/** What ?state=secrets-none, -error and -unread say for the files holds here too. */
export function conversations(state: string | null): Conversations {
  if (state === 'secrets-error') throw 'the home folder could not be read';
  const leaks = state === 'secrets-none' ? [] : [
    leak('a', 'GitHub token', 'token', 'high', 'ghp_…x7Qa', 4, 11, { file: `${PROJECTS}harbor-web/.env`, line: 2, key: 'GITHUB_TOKEN' }),
    leak('b', 'Anthropic key', 'token', 'high', 'sk-ant-…9fLm', 1, 2),
    leak('c', '.env file password', 'password', 'medium', '…', 2, 3, { file: `${PROJECTS}harbor-web/.env`, line: 8, key: 'DATABASE_PASSWORD' }),
  ];
  return { leaks: leaks.filter((l) => !taken.has(l.id)), unread: state === 'secrets-unread' ? [{ file: `${HOME}/.claude/history.jsonl`, why: 'Permission denied (os error 13)' }] : [], files: 6279, read: 6279 };
}
