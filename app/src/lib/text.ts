import { app } from './state.svelte';

const MINUTE = 60, HOUR = 3600, DAY = 86_400;

export const plural = (n: number, one: string, many = one + 's') => `${n.toLocaleString('en-US')} ${n === 1 ? one : many}`;
const WORDS = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine'];
export const words = (n: number, one: string, many = one + 's') => `${WORDS[n] ?? n.toLocaleString('en-US')} ${n === 1 ? one : many}`;

export function span(seconds: number): string {
  const s = Math.max(0, seconds);
  if (s < HOUR) return plural(Math.max(1, Math.round(s / MINUTE)), 'minute');
  if (s < 2 * DAY) return plural(Math.round(s / HOUR), 'hour');
  return plural(Math.round(s / DAY), 'day');
}
/** As the Finder counts: a thousand makes the next unit. */
export function size(bytes: number) {
  const units = ['bytes', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  for (; bytes >= 999.5 && i < units.length - 1; i++) bytes /= 1000;
  return `${bytes.toLocaleString('en-US', { maximumFractionDigits: i > 1 && bytes < 100 ? 1 : 0 })} ${units[i]}`;
}
export const ago = (at: number, now: number) => (now - at < MINUTE ? 'just now' : `${span(now - at)} ago`);
export const date = (at: number) => new Date(at * 1000).toLocaleDateString([], { day: 'numeric', month: 'short' });
export const clock = (at: number) => new Date(at * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
export const moment = (at: number, now: number) => (now - at < 20 * HOUR ? clock(at) : new Date(at * 1000).toLocaleString([], { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }));
/** The id of a Gradle plugin, from the name of its marker (group:group.gradle.plugin). Anything else: null. */
export const pluginId = (name: string): string | null => {
  const i = name.indexOf(':');
  return i > 0 && name.slice(i + 1) === `${name.slice(0, i)}.gradle.plugin` ? name.slice(0, i) : null;
};
/** A long name cut at its front, at a separator: …jvm.gradle.plugin. The whole name goes into a title attribute. */
export function tail(name: string, max = 28): string {
  if (name.length <= max) return name;
  const end = name.slice(-max), at = end.search(/[:./-]/);
  return `…${at >= 0 && at < max - 8 ? end.slice(at + 1) : end}`;
}
/** Version and project of a row, on one quiet line. */
export const quiet = (...parts: (string | undefined | false)[]) => parts.filter(Boolean).join(' · ');
export const known = (path: string) => app.data?.folders?.find((f) => f.path === path);
/** The name a person gave a project, or that of its folder, which is what people call it. */
export const own = (path: string) => known(path)?.name || (path.split('/').filter(Boolean).pop() ?? '');
/** The same, with the project it belongs to in front. */
export const folder = (path: string) => { const of = known(path)?.part_of; return of ? `${own(of)} / ${own(path)}` : own(path); };
/** Why a folder counts as part of a project. */
export const relation = (path: string) => { const f = known(path); return f?.part_of ? `${{ worktree: 'Worktree', scratch: 'Scratch folder', chosen: 'Part', '': 'Part' }[f.kind]} of ${own(f.part_of)}` : ''; };
export const home = (path: string) => path.replace(/^\/Users\/[^/]+/, '~');
/** Shells only pass a command on. What is left says who started it. */
export function chain(tool: string): string[] {
  const all = tool.split(' > ').filter(Boolean), told = all.filter((t, i) => !/^-?(login|zsh|bash|sh|fish|env|sudo)$/.test(t) && t !== all[i - 1]);
  return told.length ? told : all.slice(-1);
}

/** How serious a problem is, the worst first. Every tag, count and order goes by this. */
export const LEVELS = ['malware', 'critical', 'high', 'medium', 'low', 'unrated'] as const;
export type Level = (typeof LEVELS)[number];
export const WORD: Record<Level, string> = { malware: 'Malware', critical: 'Critical', high: 'High', medium: 'Medium', low: 'Low', unrated: 'Not rated' };
type Rated = { malware?: boolean; severity?: string; exploited?: boolean };
export const level = (p: Rated): Level => (p.malware ? 'malware' : LEVELS.find((l) => l === p.severity?.toLowerCase()) ?? 'unrated');
const tally = (all: Rated[]) => LEVELS.map((l) => all.filter((p) => level(p) === l).length);
/** Such as “1 critical, 3 high, 12 medium”. */
export const split = (all: Rated[]) => tally(all).flatMap((n, i) => (n ? [`${n} ${WORD[LEVELS[i]].toLowerCase()}`] : [])).join(', ');
export const worst = (all: Rated[]) => LEVELS[Math.min(...all.map((p) => LEVELS.indexOf(level(p))))] ?? 'unrated';
/** Malware first, then what attackers use right now, however it is rated. */
const urgency = (p: Rated) => (p.malware ? 0 : p.exploited ? 1 : 2);
export const byLevel = (a: Rated, b: Rated) => urgency(a) - urgency(b) || LEVELS.indexOf(level(a)) - LEVELS.indexOf(level(b));
/** Below zero if the first list is worse: more malware, then more exploited ones, then more critical ones, and so on down. */
export function compare(a: Rated[], b: Rated[]) {
  const ranks = (all: Rated[]) => { const [malware, ...rest] = tally(all); return [malware, all.filter((p) => urgency(p) === 1).length, ...rest]; };
  const x = ranks(a), y = ranks(b), i = x.findIndex((n, at) => n !== y[at]);
  return i < 0 ? 0 : y[i] - x[i];
}
export const names = (paths: string[]) => paths.map(folder).filter(Boolean).join(', ') || 'No project known';

export const KINDS = { software: 'Software', breach: 'Breach', 'supply-chain': 'Supply chain', accounts: 'Accounts' } as const;
const plain = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
/** Whether an entry is found by what was typed: every word of it is in one of the texts. Case and accents don't count. */
export const fits = (search: string, ...texts: (string | null | undefined)[]) => {
  const all = plain(texts.filter(Boolean).join(' '));
  return plain(search).split(/\s+/).every((word) => all.includes(word));
};
/** What a filter offers: each value once, by name, with how many entries have it. */
export function choices(ids: string[], name: (id: string) => string = (id) => id) {
  const n = new Map<string, number>();
  for (const id of ids) if (id) n.set(id, (n.get(id) ?? 0) + 1);
  return [...n].map(([id, n]) => ({ id, name: name(id), n })).sort((a, b) => a.name.localeCompare(b.name));
}
