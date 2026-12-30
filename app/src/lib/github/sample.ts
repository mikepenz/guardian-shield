// Invented repositories for the preview build. ?state=gh-missing or gh-signed-out shows what that looks like.
import type { RepoFinding, RepoReport, GitHubRepository } from '../api';

const repo = (name: string, more: Partial<GitHubRepository> = {}): GitHubRepository => ({ name: `lantern/${name}`, private: false, fork: false, archived: false, pushed: '2026-12-24T10:00:00Z', ...more });
const all = [repo('lantern-android'), repo('tide-cli'), repo('harbor-web', { private: true }), repo('mapgrid'), repo('pebble-colors', { fork: true }), repo('old-notes', { archived: true })];

export function repositories(flag: string | null): GitHubRepository[] {
  if (flag === 'gh-missing' || flag === 'gh-signed-out') throw flag;
  return all;
}

const of = (name: string, id: string, title: string, state: RepoFinding['state'], text: string, more: Partial<RepoFinding> = {}): RepoFinding => ({
  id, area: id.split('-')[0], title, state, text, why: 'A stranger’s change can run with the rights of your workflow.', fix: '', command: '', details: [], manual: false,
  link: `https://github.com/${name}/settings`, ...more,
});

export function audit(name: string): RepoReport {
  const i = all.findIndex((r) => r.name === name);
  const weak = i === 1, bad = i === 0;
  const findings = [
    of(name, 'actions-allowed', 'Which actions may run', bad ? 'bad' : 'good', bad ? 'Any action by anyone may run (“Allow all actions”, the default).' : 'Only chosen actions may run.', bad ? {
      fix: 'Allow only GitHub’s actions, your own and the ones that you name. The command names the 1 action of others that your workflows use now.',
      details: ['o/setup-tool@3d3c42e5aac5ba805825da76410c181273ba90b1'],
      command: `gh api --method PUT repos/${name}/actions/permissions -F enabled=true -f allowed_actions=selected -F sha_pinning_required=false && \\\ngh api --method PUT repos/${name}/actions/permissions/selected-actions -F github_owned_allowed=true -F verified_allowed=true \\\n  -f 'patterns_allowed[]=o/setup-tool@3d3c42e5aac5ba805825da76410c181273ba90b1'`,
    } : {}),
    of(name, 'actions-fork-approval', 'Workflows of pull requests from forks', bad ? 'bad' : 'good', bad ? 'Only first-time contributors need approval. One harmless merged change is enough to skip it.' : 'Every outside contributor needs your approval before workflows run.', bad ? {
      fix: 'Choose “Require approval for all external contributors”.',
      command: `gh api --method PUT repos/${name}/actions/permissions/fork-pr-contributor-approval -f approval_policy=all_external_contributors`,
    } : {}),
    of(name, 'release-immutable', 'Immutable releases', bad || weak ? 'weak' : 'good', bad || weak ? 'Published releases can be changed afterwards.' : 'Published releases and their files cannot be changed.', bad || weak ? {
      fix: 'Turn on “Release immutability”. It counts for new releases.', command: `gh api --method PUT repos/${name}/immutable-releases`,
    } : {}),
    of(name, 'branch-history', 'History of the default branch', 'good', 'main can be neither force-pushed nor deleted.'),
    of(name, 'code-secret-scanning', 'Secret scanning', i === 2 ? 'unknown' : 'good', i === 2 ? 'GitHub does not offer it for this repository.' : 'GitHub looks for secrets in the code.'),
    of(name, 'push-limit', 'Branches and tags in one push', 'unknown', 'GitHub gives no way to read this setting.', { manual: true, fix: 'Under “Pushes”, limit how many branches and tags one push can update to 5.' }),
  ];
  return { repository: name, private: all[i]?.private ?? false, findings };
}
