// Made-up answers for the preview. `?state=hit` has a package and a token monitor, any other state finds nothing.
import type { Answer, Incident } from './hit';

const at = Date.now() / 1000;
const not_checked = ['caches that cannot be searched by name: /Users/me/Library/pnpm/store', 'copies of packages of other ecosystems than npm and PyPI, and caches that a setting moved elsewhere', 'hooks and tasks in the settings of coding agents and editors, and traces that are not in our list', 'unknown or new malware, and what only ran in memory', 'files and processes that only an administrator can see, and other accounts', 'containers, virtual machines and CI', 'whether data was already sent'];
const checked = { folders: ['/Users/me/Development'], projects: 41, installed: 8210, cached: 3120, known_traces: 23, records: 231_000, data_from: at - 1800 };
const warning = 'Revoke tokens that may have been stolen. If you can, remove the malware first: some malware watches a stolen token and runs a destructive command once it is revoked.';

export const incident: Incident = { id: 1, opened: at - 19 * 3600, causes: [{ kind: 'package', ecosystem: 'npm', package: 'quillbox-logger', version: '1.0.4', advisory: 'MAL-0000-0000' }, { kind: 'trace', trace: 'sample' }] };

const plist = '/Users/me/Library/LaunchAgents/com.user.gh-token-monitor.plist';
const copy = '/Users/me/Development/harbor-web/node_modules/quillbox-logger';

const hit: Answer = {
  warning, problem: null,
  report: {
    at, matched: true, checked, not_checked,
    hits: [{ ecosystem: 'npm', package: 'quillbox-logger', version: '1.0.4', advisory: 'MAL-0000-0000', level: 'installed', copies: [{ path: copy, cached: false, also: [] }], listed_in: ['/Users/me/Development/harbor-web'] }],
    traces: [{ id: 'sample', name: 'Token monitor of a made-up worm', seen: 'for this preview', what: 'file', place: plist, sure: true, in_project: false, steals: 'made-up tokens', sources: ['https://example.com'] }],
  },
  steps: [
    { id: 'know', title: 'Know this before you act', text: warning, commands: [] },
    { id: 'disconnect', title: 'Disconnect from the network', text: 'Turn off Wi-Fi and pull the cable, if you can. Nothing more leaves this Mac, and a program that watches a token hears nothing back while you remove it. The steps up to replacing secrets work offline.', commands: [] },
    { id: 'quit', title: 'Quit editors, coding agents and terminals', text: 'Their extensions and hooks can start the malware again. For the commands below, open one Terminal window and stay out of project folders.', commands: [] },
    { id: 'stop', title: 'Stop what is running', text: 'The startup item is disabled first, so that it is not started again. A process is frozen before it is ended, so that it cannot react. Look at a process before you stop it.', commands: ["launchctl disable gui/$(id -u)/'com.user.gh-token-monitor'", "launchctl bootout gui/$(id -u)/'com.user.gh-token-monitor'"] },
    { id: 'move', title: 'Move out what was found', text: 'Move, don’t delete, so that you can look at it later or put it back. A match by name and version can be a private package of yours: leave what is yours. Do not run a package manager to clean up, as running a tool in a project that was hit can run its code.', commands: ['mkdir -p -m 700 "$HOME/guardian-hit-removed"', `mv -n '${plist}' "$HOME/guardian-hit-removed"/1-com.user.gh-token-monitor.plist`, `mv -n '${copy}' "$HOME/guardian-hit-removed"/2-quillbox-logger`] },
    { id: 'again', title: 'Check again', text: 'Look once more. Anything that is found again was put back, or was not stopped.', commands: [] },
    { id: 'secrets', title: 'Replace your secrets', text: 'Revoke and replace what this Mac could read, not only what the affected project used, from another device if you can. Start with what gives access to everything else or can spread the malware in your name: sign-ins to email and your password manager, then registry publish tokens, then GitHub.', commands: [] },
    { id: 'misuse', title: 'Look for what was done', text: 'New repositories, workflows, self-hosted runners, releases and published versions under your name, new keys and sign-ins, and the logs of your cloud accounts. Cleaning the Mac does not undo what was already done.', commands: [] },
    { id: 'erase', title: 'If you are not sure, erase the Mac', text: 'Cleaning is not proof. If you don’t know what ran, or it could have done anything, replace your secrets from another device, then erase the Mac and install macOS again.', commands: [] },
  ],
};

const nothing: Answer = { warning: null, problem: null, steps: [], report: { at, matched: true, checked, not_checked, hits: [], traces: [] } };

export const check = (state: string | null) => (state === 'hit' ? hit : nothing);
