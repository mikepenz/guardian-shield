// What GitHub answered. What was found lives in memory until the app quits. The list of repositories is remembered, so
// that it is there at the next start without asking GitHub again.
import { call, type GitHubRepository, type RepoReport } from '../api';
import * as store from './store';

const remembered = store.listed();

export const session = $state({
  /** A person asked for the list, now or before. */
  looked: !!remembered,
  /** When the list was asked for, in seconds. */
  at: remembered?.at ?? 0,
  busy: false, error: '',
  /** Repositories are being checked right now. */
  running: false, done: 0, total: 0,
  /** Why the checking ended early, as the code of the error. */
  stopped: '',
});
/** After one of these, asking anything else is of no use. */
const ENDS = ['gh-missing', 'gh-signed-out', 'gh-rate-limited'];
const AT_ONCE = 4;

let repos = $state.raw<GitHubRepository[] | null>(remembered?.repos ?? null);
let reports = $state.raw<Record<string, RepoReport>>({});
let errors = $state.raw<Record<string, string>>({});
let picks = $state.raw<string[]>(store.picked());
export const listed = () => repos;
export const report = (name: string): RepoReport | undefined => reports[name];
export const failed = (name: string): string | undefined => errors[name];
export const picked = () => picks;
export function pick(names: string[]) {
  picks = names;
  store.rememberPicked(names);
}

export async function list() {
  if (session.busy) return;
  session.looked = session.busy = true;
  try {
    repos = await call<GitHubRepository[]>('github_repositories');
    session.at = Date.now() / 1000;
    store.rememberListed({ at: session.at, repos });
    session.error = '';
  } catch (e) {
    // The list from before stays usable.
    session.error = String(e);
  }
  session.busy = false;
}

/** Goes up with each round and each stop, so that an earlier round ends. */
let turn = 0;
export async function audit(names: string[]) {
  if (session.running || !names.length) return;
  const mine = ++turn, queue = [...names];
  Object.assign(session, { running: true, done: 0, total: queue.length, stopped: '' });
  async function next() {
    while (mine === turn && !session.stopped) {
      const name = queue.shift();
      if (!name) return;
      try {
        const found = await call<RepoReport>('github_audit', { repository: name });
        reports = { ...reports, [name]: found };
        const { [name]: _, ...rest } = errors;
        errors = rest;
      } catch (e) {
        if (ENDS.includes(String(e))) session.stopped = String(e);
        else {
          // An old answer must not stay on screen as if it were current.
          const { [name]: _, ...rest } = reports;
          reports = rest;
          errors = { ...errors, [name]: String(e) };
        }
      }
      if (mine === turn) session.done++;
    }
  }
  await Promise.all(Array.from({ length: AT_ONCE }, next));
  if (mine === turn) session.running = false;
}
export function stop() {
  turn++;
  session.running = false;
}
