import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface Waiting {
  ecosystem: string; package: string; version: string; project: string; tool: string; at: number;
  published: number | null; allowed_at: number | null; asked: boolean; quiet: boolean; note: string;
  used: string | null; fixes: string[]; publisher: string;
}
export interface Blocked { ecosystem: string; package: string; version: string; project: string; tool: string; reason: string; advisory: string; at: number }
export interface Lane { id: string; name: string; bars: number[]; marks: { hour: number; bad: boolean }[]; projects: number }
export interface Problem { ecosystem: string; package: string; version: string; advisory: string; malware: boolean; severity: string; fixed_in: string | null; projects: string[] }
/** What is known about a project folder besides its path. */
export interface Folder { path: string; name: string; part_of: string; kind: '' | 'worktree' | 'scratch' | 'chosen' }
export interface Overview {
  now: number; folders?: Folder[];
  status: { protection: 'on' | 'off' | 'unknown'; off: boolean; paused_until: number | null; wait_days: number; packages: number; advisories: number };
  lanes: Lane[]; waiting: Waiting[]; blocked: Blocked[]; not_set_up: { tool: string; project: string; host: string; at: number }[];
  problems: number; fixable: number; malware: Problem[];
}
export interface Package {
  ecosystem: string; name: string; package: string; version: string; projects: string[]; state: 'ok' | 'problem' | 'waiting' | 'blocked';
  severity?: string; malware?: boolean; fixed_in?: string | null; problems?: number; allowed_at?: number | null; reason?: string;
}
export interface Packages { total: number; packages: Package[]; ecosystems: { id: string; name: string; n: number }[]; projects: { path: string; n: number }[] }
export interface Report { id: string; summary: string; cves: string[]; malware: boolean; severity: string; fixed_in: string | null; url: string }
export interface Details {
  ecosystem: string; name: string; package: string; version: string; page: string; update_to: string | null; reports: Report[];
  /** Projects where a person marked one of the reports as not relevant. */
  not_relevant?: { project: string; advisory: string; reason: string }[];
  uses: { project: string; version: string; first: number; last: number }[];
}
export interface Found extends Report { ecosystem: string; name: string; package: string; affected: string[]; used: boolean }
export interface Import { folders: string[]; usual: string[]; at: number | null; projects: number; packages: number; running: boolean }
/** A problem that a person marked as not relevant. `from` is the project it was marked in, which also covers what belongs to it. */
export type Marked = Problem & { reason: string; from: string };
export interface Project { path: string; gone?: boolean; kept_until?: number | null; ecosystems: string[]; packages: number; last: number; problems: Problem[]; not_relevant?: Marked[] }
export interface Statistics {
  now: number; step: 'day' | 'month'; series: { at: string; ecosystem: string; kind: 'checked' | 'waited' | 'blocked'; n: number }[];
  ecosystems: { id: string; name: string; checked: number; first: number; held: number; malware: number; problems: number }[];
  projects: { project: string; n: number }[];
}
export interface Settings {
  detailed_log: boolean; fingerprints: string | null; min_age: number; block_critical: boolean; off: boolean; interval: number; advisories_checked: number | null;
  trusted: { ecosystem: string; name: string; pattern: string }[];
  approvals: { id: number; name: string | null; package: string | null; version: string | null; expires: number | null }[];
  registries: { ecosystem: string; name: string; host: string }[]; version: string;
  /** Days a project stays after its folder is gone. */
  keep_deleted: number;
}
/** A registry and the server that stands in for it, if any. `registry` is its first host and the key. */
export interface Mirror { ecosystem: string; registry: string; name: string; url: string | null; login: 'none' | 'token' | 'password'; user: string; error: string | null }
/** How to sign in to a mirror. `keep` stays with what is saved, which the app never gets to see. */
export type Login = { kind: 'keep' } | { kind: 'none' } | { kind: 'token'; token: string } | { kind: 'password'; user: string; password: string };
export interface History { now: number; changed_at: number | null; entries: { id: number; at: number; actor: string; action: string; detail: string }[] }
export interface Setup {
  /** Runs, and is the one that came with this app. */
  service: boolean; installed: boolean; trusted: boolean; extension: 'on' | 'off' | 'missing' | ''; login: boolean;
  /** Another version of it runs than the one in this app. */
  extension_old: boolean; command: boolean; fingerprint: boolean;
  tools: { name: string; file: string; lines: string[]; state: 'ready' | 'change' | 'conflict'; why: string }[];
}

/** One thing about how well this Mac is set up. `fix` is empty if there is nothing to do. */
export interface Finding { id: string; title: string; why: string; state: 'good' | 'weak' | 'bad' | 'unknown'; text: string; fix: string }

/** A separate build with sample data, to look at every screen in a browser. */
const preview = import.meta.env.MODE === 'preview';

export async function call<T>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  if (preview) return (await import('./sample')).answer(name, args) as T;
  return invoke<T>(name, args);
}
export const ask = <T = unknown>(command: string, args: Record<string, unknown> = {}) => call<T>('ask', { command: { command, ...args } });
export const on = (event: string, f: (payload: unknown) => void) => { if (!preview) void listen(event, (e) => f(e.payload)); };

/** Errors come as short words. These say what to do. */
export function explain(e: unknown): string {
  const text = String(e);
  // An older service does not know what this app asks for.
  if (text.includes('unknown variant')) return 'This needs the new background service. Update it first.';
  return ({
    cancelled: '',
    'not-running': 'The background service is not running',
    'needs-approval': 'Allow Guardian Shield in System Settings, then try again',
    'needs-restart': 'Restart your Mac to finish',
    'no-fingerprint': 'Touch ID is not available. To use your password again: sudo guardian reset-confirmation',
    'fingerprints-changed': 'The fingerprints of this Mac changed. If that was you: sudo guardian reset-confirmation',
  } as Record<string, string>)[text] ?? text;
}
