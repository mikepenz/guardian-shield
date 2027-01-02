import { ask, call, explain, on, type Blocked, type Early, type Overview, type Setup, type Waiting } from './api';
import { plural } from './text';

export type Screen = 'overview' | 'news' | 'alerts' | 'approvals' | 'packages' | 'advisories' | 'projects' | 'statistics' | 'mac' | 'secrets' | 'github' | 'agents' | 'settings' | 'setup' | 'history' | 'repositories' | 'hit';
export interface Sheet {
  title: string; text: string; word?: string; button: string; bad?: boolean; days?: number; lines?: { file: string; remove?: string[]; add: string[] }[]; done: (days: number) => unknown;
  /** What a person does, in order, and a command for it. */
  steps?: string[]; code?: string;
  /** What to run or to add to a file, for each tool. */
  ways?: Early[];
  /** The word for the other button. Empty if there is none, as for a sheet that only tells. */
  cancel?: string;
}

export const app = $state({
  screen: 'overview' as Screen,
  /** What a screen shows in detail. */
  chosen: '',
  filter: 'all',
  ecosystem: 'all',
  project: 'all',
  /** The version whose details are open. From a project's problems, also that project and the report that was chosen. */
  details: null as { ecosystem: string; package: string; version: string; project?: string; advisory?: string } | null,
  running: true,
  data: null as Overview | null,
  setup: null as Setup | null,
  updating: false,
  /** Goes up with every change, so open screens ask again. */
  version: 0,
  toast: '',
  sheet: null as Sheet | null,
});

export function go(screen: Screen, chosen = '', filter = 'all', ecosystem = 'all', project = 'all') {
  Object.assign(app, { screen, chosen, filter, ecosystem, project, details: null });
}

let timer: ReturnType<typeof setTimeout>;
/** What went wrong needs more time to read, and to act on. */
export const fail = (e: unknown) => toast(explain(e), 12_000);
export function toast(text: string, time = 3200) {
  if (!text) return;
  app.toast = text;
  clearTimeout(timer);
  timer = setTimeout(() => (app.toast = ''), time);
}

async function look() {
  try {
    app.data = await ask<Overview>('overview');
    app.running = true;
  } catch {
    // An update starts the service again. That is no reason to leave the screen.
    app.running &&= app.updating;
  }
  app.version++;
}
let running: Promise<void> | null = null, next: Promise<void> | null = null;
/** Looks again. While one look is under way, everyone who asks waits for the one look after it, which starts later than
 *  their change did. Downloads change things hundreds of times a second, and the service takes a moment for each look. */
export function refresh(): Promise<void> {
  if (!running) return (running = look().finally(() => { running = null; }));
  return (next ??= running.then(() => { next = null; return refresh(); }));
}

/** Does something and says so. The service tells when to show the result. */
export async function act<T = unknown>(done: string, command: string, args: Record<string, unknown> = {}, answered?: (answer: T) => void) {
  try {
    const answer = await ask<T>(command, args);
    toast(done);
    answered?.(answer);
    await refresh();
    return true;
  } catch (e) {
    fail(e);
    // macOS wants a person to allow the extension. Take them to the place, instead of only telling where it is.
    if (String(e) === 'needs-approval') void openSettings();
    return false;
  }
}

export const inspect = () => call<Setup>('setup_state').then((s) => { app.setup = s; }).catch((e) => fail(e));
export const outdated = () => !!app.setup && ((app.setup.installed && (!app.setup.service || !app.setup.trusted)) || app.setup.extension_old);

/** Brings the parts that run outside of the app to its version. macOS asks for the password. */
export async function update() {
  if (app.updating || !app.setup) return;
  app.updating = true;
  try {
    if (!app.setup.service || !app.setup.trusted) await call('install_service');
    if (app.setup.extension_old) await ask('protection', { on: true });
    toast('Everything is up to date');
  } catch (e) { fail(e); }
  app.updating = false;
  await inspect();
  await refresh();
}

export function start() {
  void refresh();
  void inspect();
  on('changed', () => void refresh());
  // Ages and times move on without any download.
  setInterval(() => { if (!document.hidden) void refresh(); }, 60_000);
}

export interface Held extends Waiting { id: string; projects: string[] }
/** One entry per version, with every project that wants it. */
export function held(all: Waiting[]): Held[] {
  const found = new Map<string, Held>();
  for (const w of all) {
    const id = `${w.ecosystem} ${w.package} ${w.version}`;
    const known = found.get(id);
    if (!known) found.set(id, { ...w, id, projects: w.project ? [w.project] : [] });
    else {
      if (w.project && !known.projects.includes(w.project)) known.projects.push(w.project);
      known.asked ||= w.asked;
      known.quiet ||= w.quiet;
      known.note ||= w.note;
      known.used ??= w.used;
      known.fixes = [...new Set([...known.fixes, ...w.fixes])];
    }
  }
  return [...found.values()];
}
/** What waits for an answer, with downloads that are kept open first, as their time runs out. */
export const asking = () => held(app.data?.waiting ?? []).filter((w) => w.asked && !w.quiet)
  .sort((a, b) => (a.held_until ?? Infinity) - (b.held_until ?? Infinity));

/** Refusals that a person put away in the menu bar window, and when. That window lives as long as the app and only shows
 *  the last hour, so nothing has to be stored. */
const putAway = $state<Record<string, number>>({});
const stoppedKey = (b: Blocked) => `${b.ecosystem} ${b.package} ${b.version}`;
export function putBlockedAway(b: Blocked) { putAway[stoppedKey(b)] = app.data?.now ?? b.at; }
/** What was refused within the last hour for another reason than malware, and still needs a look. */
export const stopped = () => app.data?.blocked.find((b) => b.reason !== 'malware' && app.data!.now - b.at < 3600 && b.at > (app.data!.cleared ?? 0)
  && !((putAway[stoppedKey(b)] ?? 0) > app.data!.now - 86_400));
export const isOff = () => !!app.data && (app.data.status.off || app.data.status.protection === 'off');

export const link = (url: string) => call('open_link', { url }).catch((e) => fail(e));
/** Trust has no end and covers versions nobody has seen yet, so it needs a second look. */
export const trust = (ecosystem: string, name: string, patterns: string[], done?: () => unknown) => (app.sheet = {
  title: `Always trust ${name}?`, bad: true, button: 'Always trust',
  text: `${patterns.some((p) => p.endsWith('*')) ? `New versions of every package under ${patterns.join(' and ')} come through at once, also of packages that don’t exist yet.` : 'Every new version comes through the moment it is published.'} If someone takes over the publisher’s account, nothing holds their version back until it is reported as malware. To get one version, allow only that version instead.`,
  done: async () => { for (const pattern of patterns) if (!(await act(`${name} is trusted`, 'trust', { ecosystem, pattern }))) return; await done?.(); },
});
/** Everything else stays checked, so this asks once and explains what is lost. */
export const allowUnsigned = (ecosystem: string, name: string) => (app.sheet = {
  title: `Allow ${name} without a signature?`, bad: true, button: 'Allow without',
  text: 'New versions still wait, and known malware stays blocked. But nobody can tell whether a file comes from its publisher or was changed later.',
  done: () => act(`${name} needs no signature`, 'rule', { kind: 'unsigned', ecosystem, pattern: name, on: true }),
});
export const deny = (ecosystem: string, name: string) => act(`${name} is blocked from now on`, 'rule', { kind: 'deny', ecosystem, pattern: name, on: true });
export const allowAll = () => (app.sheet = {
  title: 'Allow everything for 1 hour?', bad: true, button: 'Allow everything',
  text: 'Every new version comes through without the wait, in every project and container, also for tools and agents that run in the background. Known malware is still blocked. To get one package, allow only that one.',
  done: () => act('New versions come through for 1 hour', 'allow-all', { minutes: 60 }),
});
type Release = Pick<Waiting, 'ecosystem' | 'package' | 'version'> & { tool?: string };
/** Tools with a wait of their own refuse a version that was allowed early. This shows the way past that, if there is one. */
export async function showEarly(w: Release) {
  const ways = await call<Early[]>('early', { ecosystem: w.ecosystem, package: w.package, version: w.version, asked: w.tool ?? '' }).catch(() => []);
  if (ways.length) app.sheet = { title: `${w.package} ${w.version} is allowed`, text: 'New versions also wait in the settings of your package manager. To use this one now, do this in the project:', ways, button: 'Done', cancel: '', done: () => {} };
  return ways.length > 0;
}
/** The menu bar window is too small for more, so it only tells where that is. `once` allows one download, and leaves nothing behind. */
export async function allow(w: Release, small = false, once = false) {
  const done = once ? `Allowed ${w.package} ${w.version} once. Run the install within an hour.` : `Allowed ${w.package} ${w.version}. Run the install again.`;
  if (!(await act(done, 'allow', { ecosystem: w.ecosystem, package: w.package, version: w.version, once }))) return;
  if (!small) await showEarly(w);
}
/** Several versions at once, so a person confirms once for all that they allow. */
export async function decide(allowed: Waiting[], kept: Waiting[]) {
  const all = (command: string, list: Waiting[]) => list.map((w) => ({ command, ecosystem: w.ecosystem, package: w.package, version: w.version }));
  const done = [allowed.length && `Allowed ${plural(allowed.length, 'version')}. Run the install again.`, kept.length && `${plural(kept.length, 'version')} stay${kept.length === 1 ? 's' : ''} in the list.`];
  let worked = true;
  try {
    await call('ask_together', { commands: [...all('allow', allowed), ...all('keep-waiting', kept)] });
    toast(done.filter(Boolean).join(' '));
  } catch (e) { fail(e); worked = false; }
  // Also after a failure, as some may have gone through before it.
  await refresh();
  return worked;
}
export const clearWaiting = () => act('Cleared. Nothing was allowed, and it comes back when it’s asked for again.', 'clear-waiting');
export const wait = (w: Waiting) => act('It stays in the list until it is old enough', 'keep-waiting', { ecosystem: w.ecosystem, package: w.package, version: w.version });
export const pause = () => (app.data?.status.paused_until ? act('New versions wait again', 'resume') : act('New versions come through for 15 minutes', 'allow-all', { minutes: 15 }));
export const turnOn = () => act('Protection is on', 'protection', { on: true });
export const openSettings = () => call('open_settings').catch((e) => fail(e));
export async function copy(text: string, what: string) {
  await navigator.clipboard.writeText(text);
  toast(`${what} copied`);
}
