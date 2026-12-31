import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface Waiting {
  /** Until when a download of it is kept open for an answer. */
  held_until?: number | null;
  ecosystem: string; package: string; version: string; project: string; tool: string; at: number;
  published: number | null; allowed_at: number | null; asked: boolean; quiet: boolean; note: string;
  used: string | null; fixes: string[]; publisher: string;
  /** `unsigned` if it lacks a signature, `other-signer` if its key is new, else empty or absent. */
  why?: string;
}
export interface Blocked { ecosystem: string; package: string; version: string; project: string; tool: string; reason: string; advisory: string; url?: string; at: number }
export interface Lane { id: string; name: string; bars: number[]; marks: { hour: number; bad: boolean }[]; projects: number }
export interface Problem { ecosystem: string; package: string; version: string; advisory: string; malware: boolean; severity: string; fixed_in: string | null; projects: string[]; /** Attackers use it right now. An older service does not tell. */ exploited?: boolean }
/** What is known about a project folder besides its path. */
/** `archived` is told by the service for the folder itself, not for the ones that belong to it. An older one tells nothing. */
export interface Folder { path: string; name: string; part_of: string; kind: '' | 'worktree' | 'scratch' | 'chosen'; archived?: boolean }
export interface Overview {
  now: number; folders?: Folder[];
  status: { protection: 'on' | 'off' | 'unknown'; off: boolean; paused_until: number | null; wait_days: number; packages: number; advisories: number; news?: number;
    /** Networks of virtual machines that are not containers. An older service does not tell. */
    other_machines?: number;
    /** The address of the server on this Mac, while tools are told to ask it and macOS trusts nothing of ours. */
    tools_ask?: string | null;
    /** Another program holds the port of that server. An older service does not tell. */
    port_taken?: boolean };
  lanes: Lane[]; bytes?: number; waiting: Waiting[]; blocked: Blocked[];
  /** When the list of approvals was last cleared. Missing while an older service runs. */
  cleared?: number; not_set_up: { tool: string; project: string; host: string; at: number }[];
  problems: number; fixable: number; malware: Problem[];
  /** Files that are not the ones their source lists. An older service does not look. */
  differing?: { ecosystem: string; name: string; package: string; version: string }[];
  /** Versions that stand for other code than before. */
  moved?: Version[];
}
export interface Version { ecosystem: string; name: string; package: string; version: string }
/** What one version stood for, such as a commit, the one that was seen first first. `fine` is why a person accepted it. */
export interface Sight { stands_for: string; seen: number; projects: string[]; fine: string | null; compare?: string | null }
/** How a download that did not pass through us compares with the list of its source. */
export type Compared = 'matches' | 'differs' | 'no-checksum' | 'unchecked';
export interface Package {
  ecosystem: string; name: string; package: string; version: string; projects: string[]; state: 'ok' | 'problem' | 'waiting' | 'blocked';
  check?: Compared; moved?: boolean; unversioned?: boolean; severity?: string; malware?: boolean; exploited?: boolean; fixed_in?: string | null; problems?: number; allowed_at?: number | null; reason?: string; why?: string;
}
export interface Packages { total: number; packages: Package[]; ecosystems: { id: string; name: string; n: number }[]; projects: { path: string; n: number; archived?: boolean }[] }
export interface Report { id: string; also?: string[]; summary: string; cves: string[]; malware: boolean; severity: string; fixed_in: string | null; url: string; exploited?: boolean; /** What the report says. Only new ones have it. */ text?: string }
export interface Details {
  ecosystem: string; name: string; package: string; version: string; page: string; update_to: string | null; reports: Report[];
  /** It comes from a server that we do not cover. `check` is there for one version of a download that can be compared. */
  outside?: boolean; check?: Compared | null;
  moved?: { open: boolean; sights: Sight[] } | null;
  /** Not so for a branch or a commit, which reports of known problems cannot name. */
  versioned?: boolean;
  /** Projects where a person marked one of the reports as not relevant. */
  not_relevant?: { project: string; advisory: string; reason: string }[];
  uses: { project: string; version: string; first: number; last: number }[];
}
export interface Found extends Report { ecosystem: string; name: string; package: string; affected: string[]; used: boolean }
/** A problem on the list of those that are exploited right now. It names a product, not a package. */
export interface Exploit { cve: string; added: string; vendor: string; product: string; name: string; url: string }
export interface FeedRow { ecosystem: string; name: string; package: string; advisory: string; summary: string; severity: string; exploited: boolean; more: number }
/** One thing that a feed brought. `listed` is the word of the person's list that it names. */
export interface NewsItem { feed: string; source: string; kind: 'software' | 'breach' | 'supply-chain' | 'accounts'; key: string; day: string; severity: string; subject: string; title: string; summary: string; url: string; listed: string | null }
export interface Alerts {
  feeds: { id: string; name: string; what: string; on: boolean; checked: number | null }[];
  words: string[]; list_min: number; rest_min: number; total: number; examples: NewsItem[];
}
export interface FeedDay { day: string; news: NewsItem[]; rows: FeedRow[]; not_shown: number; hidden: number; malware: { ecosystem: string; name: string; n: number; some: string[] }[]; exploited: Omit<Exploit, 'added'>[] }
/** What was reported in the last days. `you` is what of it is about packages that projects here use. */
export interface Feed {
  today: string; yesterday: string; all: boolean; checked: number | null; older: number; days: FeedDay[];
  /** What of the news names a word of the list, the words, and the feeds that are on. */
  listed: NewsItem[]; words: string[]; feeds: { id: string; name: string }[];
  you: { ecosystem: string; name: string; package: string; version: string; advisory: string; summary: string; severity: string; malware: boolean; exploited: boolean; fixed_in: string | null; projects: string[] }[];
}
export interface Import { folders: string[]; usual: string[]; at: number | null; projects: number; packages: number; running: boolean }
/** A problem that a person marked as not relevant. `from` is the project it was marked in, which also covers what belongs to it. */
export type Marked = Problem & { reason: string; from: string };
export interface Project { path: string; archived?: boolean; gone?: boolean; kept_until?: number | null; ecosystems: string[]; packages: number; last: number; problems: Problem[]; not_relevant?: Marked[]; moved?: Version[] }
/** What comes through right now. `seconds` are the last two minutes, the newest last. `recent` are the latest downloads, the newest first. */
export interface Live {
  now: number;
  seconds: { checked: number; waited: number; blocked: number; bytes: number }[];
  recent: { n: number; at: number; ecosystem: string; package: string; version: string; result: string; project: string; tool: string; bytes: number }[];
}
export interface Statistics {
  now: number; step: 'day' | 'month'; series: { at: string; ecosystem: string; kind: 'checked' | 'waited' | 'blocked'; n: number; bytes?: number }[];
  ecosystems: { id: string; name: string; checked: number; bytes?: number; first: number; held: number; malware: number; problems: number }[];
  projects: { project: string; n: number; bytes?: number }[];
  /** Sizes, which an older service does not count. `since` is the first download with a size. */
  traffic?: {
    total: number; again: number; since: number | null;
    repeated: { ecosystem: string; name: string; package: string; version: string; file: string; n: number; bytes: number; projects: string[] }[];
  };
}
/** One setting that every kind of package has its own answer for. */
export interface Choice { ecosystem: string; name: string; on: boolean; usual?: boolean; text?: string }
export interface Settings {
  detailed_log: boolean; fingerprints: string | null; pin?: boolean; min_age: number; block_critical: boolean; block_high?: boolean; off: boolean; interval: number; advisories_checked: number | null;
  trusted: { ecosystem: string; name: string; pattern: string }[];
  /** Missing while an older service runs. */
  denied?: { ecosystem: string; name: string; pattern: string }[]; unsigned?: { ecosystem: string; name: string; pattern: string }[];
  approvals: { id: number; ecosystem: string | null; name: string | null; package: string | null; version: string | null; expires: number | null;
    /** It is for one download only. An older service does not tell. */
    once?: boolean;
    /** When a version that was allowed early stops needing that. The approval is removed then. An older service does not tell. */
    old_enough_at?: number | null }[];
  registries: { ecosystem: string; name: string; host: string }[]; version: string;
  /** Whether repositories without encryption are refused. Absent from an older service. */
  require_https?: boolean;
  /** Missing or null where no signatures of publishers are insisted on, and from an older service. */
  old_signatures?: boolean | null;
  /** Which kinds have to be signed. Only those that can be. Absent from an older service, as is `waits`. */
  signed?: Choice[];
  waits?: Choice[];
  /** Days a project stays after its folder is gone. */
  keep_deleted: number;
  /** Minutes a download that could be allowed is kept open for an answer, 0 for not at all. Absent from an older service. */
  hold_minutes?: number;
  /** Whether tools of this kind may go to the registry unchecked while tools ask the server on this Mac. `served`: that server has a place for it. Absent from an older service. */
  direct?: Direct[];
}
export interface Direct { ecosystem: string; name: string; on: boolean; served: boolean }
/** A registry and the server that stands in for it, if any. `registry` is its first host and the key. */
export interface Mirror { ecosystem: string; registry: string; name: string; url: string | null; login: 'none' | 'token' | 'password'; user: string; error: string | null }
/** How to sign in to a mirror. `keep` stays with what is saved, which the app never gets to see. */
export type Login = { kind: 'keep' } | { kind: 'none' } | { kind: 'token'; token: string } | { kind: 'password'; user: string; password: string };
/** A repository besides the public ones, found in settings or lockfiles.
 *  `open`: used, not checked. `refused`: without encryption. `unsafe`: the same, but it was allowed. */
export interface Repository { id: number; ecosystem: string; name: string; address: string; host: string; status: 'checked' | 'open' | 'refused' | 'unsafe'; can_be_checked: boolean; allowed: boolean; waits: boolean; places: string[] }
export interface History { now: number; changed_at: number | null; entries: { id: number; at: number; actor: string; action: string; detail: string }[] }
/** How downloads are checked: with a certificate that macOS trusts, or by a server on this Mac that tools are told to ask, over HTTPS or not. */
export type Mode = 'certificate' | 'local' | 'local-plain';
/** What a switch will do, and what has to be said before it. */
export interface ModePlan { mode: Mode; steps: string[]; warning: string | null }
export interface Setup {
  /** Runs, and is the one that came with this app. */
  service: boolean; installed: boolean;
  /** Nothing is left to trust. Also true where macOS is not meant to trust anything of ours: `mode` says which it is. */
  trusted: boolean;
  /** Absent from an older app. */
  mode?: Mode; address?: string | null;
  extension: 'on' | 'off' | 'missing' | ''; login: boolean;
  /** Another version of it runs than the one in this app. */
  extension_old: boolean; command: boolean; container: boolean | null; fingerprint: boolean;
  tools: { name: string; file: string; lines: string[]; state: 'ready' | 'change' | 'conflict'; why: string; /** It sends the tool to the server on this Mac. */ server?: boolean }[];
}

/** One thing about how well this Mac is set up. `fix` is empty if there is nothing to do. */
/** How a tool with a wait of its own takes a version that was allowed early: a command, or lines for a file of the project. */
export interface Early { tool: string; file: string | null; code: string; note: string }
export interface Finding { id: string; title: string; why: string; state: 'good' | 'weak' | 'bad' | 'unknown'; text: string; fix: string; /** System Settings has a page for it. */ pane?: boolean; /** What the app can change to fix it. */ changes?: { file: string; remove: string[]; add: string[] }[] }

/** A secret in plain text. It never holds the secret, only where it is and what kind it is. */
export interface SecretFinding {
  id: string; source: string; title: string; file: string; line: number; key: string;
  kind: 'token' | 'password' | 'access-key' | 'session-token' | 'private-key' | 'secret';
  hint: string; severity: 'medium' | 'high' | 'critical'; others_can_read: boolean; in_project: boolean;
}
export type Vault = 'onepassword' | 'protonpass';
export interface SecretStep { text: string; copy: string | null }
export interface Secret { finding: SecretFinding; plan: Record<Vault, SecretStep[]> }
export interface Secrets { findings: Secret[]; unread: { file: string; why: string }[]; projects: number }

/** A secret that is in conversations with AI agents, told once however often it was said. */
export interface Leak {
  id: string; title: string; kind: SecretFinding['kind']; hint: string; severity: SecretFinding['severity'];
  conversations: number; times: number;
  /** The newest first, not necessarily all. */
  spots: { agent: string; file: string; line: number; folder: string | null; day: string | null }[];
  still_in: { file: string; line: number; key: string } | null;
}
export interface Conversations { leaks: Leak[]; unread: Secrets['unread']; files: number; read: number }
/** What taking a secret out of the conversations did. `left` says that it is still found somewhere. */
export interface Removed { places: number; files: number; failed: Secrets['unread']; left: boolean }

/** A repository that the person owns. */
export interface GitHubRepository { name: string; private: boolean; fork: boolean; archived: boolean; pushed: string }
/** One check of a repository. `command` changes it and is for the person to run. `manual` is what GitHub tells nothing about. */
export interface RepoFinding {
  id: string; area: string; title: string; why: string; state: Finding['state']; text: string; fix: string;
  link: string; manual: boolean; details: string[]; command: string;
}
export interface RepoReport { repository: string; private: boolean; findings: RepoFinding[] }

/** The check for secrets before commits: Git's settings, and which Git on this Mac runs it. */
export interface CommitCheck {
  /** `strict` also stops commits that skip hooks, `named` also warns about passwords by their name. */
  on: boolean; strict: boolean; named: boolean; current: boolean; problem: string | null;
  preview: { file: string; lines: string[] }; strict_preview: { file: string; lines: string[] }; named_preview: { file: string; lines: string[] };
  gits: { path: string; version: string; covered: boolean }[];
  /** Whose tokens are known, and whether one can stop a commit. */
  services: { name: string; stops: boolean }[];
}
/** What stopped a commit. `hint` never holds more than the start and end of a token. */
export interface Stopped { id: string; repository: string; file: string; line: number; kind: string; hint: string; at: number; note: string }
/** What a person let through, in its file or everywhere. */
export interface Passed { id: string; everywhere: boolean; repository: string; file: string; kind: string; hint: string; at: number }
/** `pinned`: commits may not add versions that are not pinned. An older service does not say. */
export interface Commits { now: number; stopped: Stopped[]; allowed: Passed[]; pinned?: boolean }

/** One program that opened a file with secrets, and that is not known to use it. `level` 2 was told to the person. */
export interface Read {
  id: string; program: string; signer: string; parents: string; kind: string; file: string; wrote: boolean;
  level: 1 | 2; why: string; score: number | null; first: number; last: number; count: number;
  /** What accepting would hold on to: `team:…` the developer’s program, `file:…` exactly this file. Empty: it can’t be accepted. */
  who: string;
  /** Why it can’t. Missing or empty beside an empty `who`: seen by a version that did not note it. */
  refused?: string;
  /** 0: the signer is only what it says. 1: checked with Apple’s certificate. 2: and no code can be put into it. */
  proof: 0 | 1 | 2;
}
/** A program that a person said may open a file, or with `file` empty, may read and change all of them. */
export interface Accepted { who: string; program: string; file: string; wrote: boolean; at: number }
/** Watching who opens files with secrets. `state` is what the watcher does now, `available` whether this build has one. */
export interface Watched {
  now: number; on: boolean; available: boolean; state: 'off' | 'missing' | 'running' | 'no-access' | 'failed'; detail: string;
  model: { on: boolean; has_key: boolean; name: string; problem: string | null; threshold: number };
  accesses: Read[]; accepted: Accepted[];
}

/** A separate build with sample data, to look at every screen in a browser. */
const preview = import.meta.env.MODE === 'preview';

export async function call<T>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  if (preview) return (await import('./sample')).answer(name, args) as T;
  return invoke<T>(name, args);
}
/** Questions that only read. What they answered last is shown when a screen is opened again, until the new answer is there. */
const READS = new Set(['packages', 'projects', 'statistics', 'history']);
const seen = new Map<string, unknown>();
const MOST_SEEN = 40;
const keyOf = (command: string, args: Record<string, unknown>) => `${command} ${JSON.stringify(args)}`;
/** The last answer to this question, or null if there was none yet. Only for display. Whatever is changed is asked of the service. */
export const last = <T>(command: string, args: Record<string, unknown> = {}): T | null => (seen.get(keyOf(command, args)) as T | undefined) ?? null;
export async function ask<T = unknown>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const answer = await call<T>('ask', { command: { command, ...args } });
  if (READS.has(command)) {
    const key = keyOf(command, args);
    seen.delete(key);
    seen.set(key, answer);
    // The oldest goes first, so that searches do not pile up.
    if (seen.size > MOST_SEEN) seen.delete(seen.keys().next().value!);
  }
  return answer;
}
export const on = (event: string, f: (payload: unknown) => void) => { if (!preview) void listen(event, (e) => f(e.payload)); };

/** Errors come as short words. These say what to do. */
export function explain(e: unknown): string {
  const text = String(e);
  // An older service does not know what this app asks for.
  if (text.includes('unknown variant')) return 'This needs the new background service. Update it first.';
  // macOS only lets an app in Applications change a network extension.
  if (text.includes('must be in /Applications')) return 'The network extension was left as it is. To update it, move Guardian Shield to the Applications folder. The current one keeps working.';
  if (text === 'not-a-pattern') return 'Enter the full name of a package, or everything below a scope or group, such as @scope/* or com.example.*';
  if (text.startsWith('distrusted ')) return `Your Mac doesn’t trust the certificate of ${text.slice(11)}, so nothing was changed. Add it to Keychain Access and trust it there, if you know the server is right. Then try again.`;
  if (text.startsWith('pin-w')) {
    const minutes = Math.ceil(Number(text.split(' ')[1]) / 60);
    return minutes && text.startsWith('pin-wait') ? `Too many wrong PINs. Try again in ${minutes} ${minutes === 1 ? 'minute' : 'minutes'}.` : 'Too many wrong PINs. Wait a minute, then try again.';
  }
  return ({
    'not-removed-off': 'Nothing was removed, but protection is still off. Turn it on again.',
    'pins-differ': 'The two PINs were not the same. Nothing was changed.',
    cancelled: '',
    // A service refuses what it does not know as something nobody confirmed.
    'not-confirmed': 'The background service is from another version. Update it in Settings.',
    'gh-missing': 'GitHub’s command line tool `gh` is not installed. To install it: brew install gh',
    'gh-signed-out': '`gh` is not signed in to GitHub. Run “gh auth login” in a terminal, then try again.',
    'gh-not-admin': 'Only an administrator of the repository can read its settings.',
    'gh-rate-limited': 'GitHub takes no more questions for now. Try again in an hour.',
    'not-running': 'The background service is not running',
    'needs-approval': 'Turn on Guardian Shield under Network Extensions in System Settings (opened for you), then try again',
    'needs-restart': 'Restart your Mac to finish',
    'no-fingerprint': 'Touch ID is not available. To use your password again: sudo guardian reset-confirmation',
    'fingerprints-changed': 'The fingerprints of this Mac changed. If that was you: sudo guardian reset-confirmation',
  } as Record<string, string>)[text] ?? text;
}
