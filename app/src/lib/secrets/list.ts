// How findings are named, grouped and summed up. A source that needs its own way has a rule in `RULES`.
import type { Secret, SecretFinding, Secrets } from '../api';
import { byLevel, compare, home, own, plural } from '../text';

interface Rule {
  /** What the finding is listed under. */
  place: (f: SecretFinding) => { id: string; title: string; note: string };
  /** `name` says which one it is, `about` is one line each on what it is and where in the group. */
  row: (f: SecretFinding) => { name: string; about: string[] };
  /** The last look covered less than the one before, so a finding it left out may still be there. */
  narrower?: (before: Secrets, next: Secrets) => boolean;
}

const FILE: Rule = {
  place: (f) => ({ id: f.file, title: home(f.file), note: '' }),
  row: (f) => ({ name: f.title, about: [[f.key, start(f)].filter(Boolean).join(' · '), `Line ${f.line}`] }),
};
const folder = (file: string) => file.slice(0, file.lastIndexOf('/'));
const RULES: Record<string, Rule> = {
  // Many files with the same name: they go by their project, and each variable by its own name.
  dotenv: {
    place: (f) => ({ id: folder(f.file), title: own(folder(f.file)), note: home(folder(f.file)) }),
    row: (f) => ({ name: f.key, about: [[`${f.title.replace('.env file ', '')} in ${f.file.split('/').pop()}, line ${f.line}`, start(f)].filter(Boolean).join(' · ')] }),
    narrower: (before, next) => next.projects < before.projects,
  },
};
const rule = (f: SecretFinding) => RULES[f.source] ?? FILE;

export const row = (f: SecretFinding) => rule(f).row(f);
/** The public start of a known sort of token. A bare `…` says nothing. */
export const start = (f: SecretFinding) => (f.hint.length > 1 ? f.hint : '');

export interface Group { id: string; title: string; note: string; of: Secret[] }
const worstOf = (g: Group) => g.of.map((s) => s.finding);

/** Worst first, both the groups and what is in them. */
export function groups(all: Secret[]): Group[] {
  const found = new Map<string, Group>();
  for (const s of all) {
    const place = rule(s.finding).place(s.finding);
    const group = found.get(place.id) ?? { ...place, of: [] };
    group.of.push(s);
    found.set(place.id, group);
  }
  for (const g of found.values()) g.of.sort((a, b) => byLevel(a.finding, b.finding) || a.finding.file.localeCompare(b.finding.file) || a.finding.line - b.finding.line);
  return [...found.values()].sort((a, b) => compare(worstOf(a), worstOf(b)) || a.id.localeCompare(b.id));
}

export const matches = (s: Secret, search: string) => {
  const f = s.finding;
  return `${f.title} ${home(f.file)} ${f.key}`.toLowerCase().includes(search.trim().toLowerCase());
};

/** What an earlier look found and this one did not. A file that could not be read says nothing. */
export function missing(gone: Secret[], before: Secrets, next: Secrets): Secret[] {
  const found = new Set(next.findings.map((s) => s.finding.id)), unread = new Set(next.unread.map((u) => u.file));
  return [...gone, ...before.findings].filter((s) => !found.has(s.finding.id) && !unread.has(s.finding.file) && !rule(s.finding).narrower?.(before, next));
}

/** One honest sentence about what was found, and one line that says what it covers. */
export function verdict(data: Secrets, open: number): [string, string] {
  const projects = data.projects ? `The .env files of ${plural(data.projects, 'known project')} were included.` : 'No project is known yet, so no .env files were looked at.';
  if (open) return [`${plural(open, 'secret')} ${open === 1 ? 'is' : 'are'} readable by any program you start.`, `Move ${open === 1 ? 'it' : 'each one'} into 1Password or Proton Pass. You do the steps, the app changes nothing. ${projects}`];
  if (data.findings.length) return ['Nothing left to move.', `Everything that was found is marked as not a secret. ${projects}`];
  if (data.unread.length) return ['No secrets found in what could be read.', `${plural(data.unread.length, 'file')} could not be read, so ${data.unread.length === 1 ? 'it doesn’t' : 'they don’t'} count as clean. ${projects}`];
  return ['No secrets in plain text found.', `The usual settings files, shell profiles and SSH keys were looked at. ${projects}`];
}
