import type { RepoFinding, RepoReport } from '../api';

/** About how many questions one repository takes, of the 5,000 that GitHub answers in an hour. */
export const QUESTIONS = 30;

export const count = (report: RepoReport, ...states: RepoFinding['state'][]) => report.findings.filter((f) => !f.manual && states.includes(f.state)).length;

/** The groups that the findings of a repository are shown in, the ones to act on first. */
export function groups(report: RepoReport) {
  const of = (state: RepoFinding['state']) => report.findings.filter((f) => !f.manual && f.state === state);
  return [
    { title: 'To change', of: [...of('bad'), ...of('weak')] },
    { title: 'Check by hand', of: report.findings.filter((f) => f.manual) },
    { title: 'Not checked', of: of('unknown') },
    { title: 'Good', of: of('good') },
  ].filter((g) => g.of.length);
}

/** Higher is worse, and repositories that were not checked come last. */
export const weight = (report: RepoReport | undefined) => (report ? 1 + count(report, 'bad') * 1000 + count(report, 'weak') : 0);
