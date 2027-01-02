export interface Place { path: string; cached: boolean; also: string[] }
export interface Hit { ecosystem: string; package: string; version: string; advisory: string; level: 'listed' | 'cached' | 'installed'; copies: Place[]; listed_in: string[] }
export interface Trace { id: string; name: string; seen: string; what: string; place: string; sure: boolean; in_project: boolean; steals: string; sources: string[] }
export interface Report {
  at: number; matched: boolean; hits: Hit[]; traces: Trace[]; not_checked: string[];
  checked: { folders: string[]; projects: number; installed: number; cached: number; known_traces: number; records: number | null; data_from: number | null };
}
/** What a person can do, with commands to run by hand. */
export interface Step { id: string; title: string; text: string; commands: string[] }
export interface Answer { report: Report; steps: Step[]; warning: string | null; problem: string | null }
export type Cause = { kind: 'package'; ecosystem: string; package: string; version: string; advisory: string } | { kind: 'trace'; trace: string } | { kind: 'said' };
export interface Incident { id: number; opened: number; causes: Cause[] }

export const LEVELS = {
  installed: ['Installed', 'It is in a project or an environment. Treat it as run.'],
  cached: ['Cached', 'Only a download cache has it. It may have run elsewhere.'],
  listed: ['Listed', 'A lockfile or the history names it, and no copy was found. It may have run when it was installed.'],
} as const;

/** What said so, in a few words. */
export function causes(all: Cause[]): string {
  const names = all.flatMap((c) => (c.kind === 'package' ? [`${c.package} ${c.version}`] : []));
  const parts = names.slice(0, 3);
  if (names.length > 3) parts.push(`${names.length - 3} more packages`);
  if (all.some((c) => c.kind === 'trace')) parts.push('traces of known malware');
  if (all.some((c) => c.kind === 'said')) parts.push('you said that you ran something');
  return parts.join(', ');
}

/** Something that code which ran could have reached, and how to replace it. Never a value. */
export interface Item { id: string; rank: number; title: string; place: string | null; line: number | null; replace: string; misuse: string }
export interface Reach { groups: { rank: number; title: string }[]; items: Item[]; unread: { file: string; why: string }[] }
