// What each group of checks is about, and the sentence at the top when one of its findings is the worst.
import type { Finding } from '../api';

interface Area { prefix: string; title: string; name: string; bad: string; weak: string }
const AREAS: Area[] = [
  { prefix: 'sudo-', title: 'Administrator rights', name: 'administrator rights', bad: 'Administrator rights are easy to get.', weak: 'Administrator rights could be safer.' },
  { prefix: 'mac-', title: 'macOS', name: 'settings of macOS', bad: 'This Mac is missing protection.', weak: 'This Mac could be safer.' },
  { prefix: 'tools-', title: 'Package managers', name: 'package managers', bad: 'Your package managers are not safe.', weak: 'Your package managers could be safer.' },
  { prefix: 'git-', title: 'Git', name: 'Git', bad: 'Git is not safe.', weak: 'Git could be safer.' },
  { prefix: 'editors-', title: 'Editors', name: 'editors', bad: 'Your editors are not safe.', weak: 'Your editors could be safer.' },
];
const OTHER: Area = { prefix: '', title: 'Other settings', name: 'other settings', bad: 'This Mac is not well protected.', weak: 'This Mac could be safer.' };
const area = (f: Finding) => AREAS.find((a) => f.id.startsWith(a.prefix)) ?? OTHER;

/** By what they are about, in the order of the list above. */
export const byArea = (all: Finding[]) => [...AREAS, OTHER].map((a) => ({ title: a.title, of: all.filter((f) => area(f) === a) })).filter((a) => a.of.length);

/** Worst first. What could not be checked never counts as good. */
const ORDER = ['bad', 'weak', 'unknown', 'good'] as const;
export const worstFirst = (all: Finding[]) => [...all].sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state));

/** One honest sentence for the worst state, and one line that explains it. */
export function verdict(all: Finding[]): [string, string] {
  const worst = worstFirst(all)[0];
  if (!worst) return ['Nothing was checked.', 'The background service sent no results, so nothing is known about this Mac.'];
  const count = (...states: Finding['state'][]) => all.filter((f) => states.includes(f.state)).length;
  const change = count('bad', 'weak'), unknown = count('unknown'), of = (n: number) => `${n} of ${all.length} checks`;
  const missing = unknown ? ` ${of(unknown)} gave no answer.` : '';
  if (worst.state === 'bad') return [area(worst).bad, `${of(change)} ${change === 1 ? 'needs' : 'need'} a change. Start with the first one.${missing}`];
  if (worst.state === 'weak') return [area(worst).weak, `Nothing is wide open, but ${of(change)} ${change === 1 ? 'is' : 'are'} worth a change.${missing}`];
  if (worst.state === 'unknown') return ['Some things could not be checked.', `${of(unknown)} gave no answer. ${unknown === 1 ? 'It doesn’t' : 'They don’t'} count as good.`];
  return ['This Mac is set up well.', `All ${all.length} checks passed. So far they cover ${new Intl.ListFormat('en').format(new Set(all.map((f) => area(f).name)))}.`];
}
