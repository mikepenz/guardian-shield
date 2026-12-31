// Whether macOS shows what Guardian Shield wants to tell, and the reminder while it doesn't.
import { call } from './api';
import { fail } from './state.svelte';

/** `ask` while macOS has not asked yet, `silent` while notifications only go to the list, without a banner. */
export type Permission = 'allowed' | 'ask' | 'denied' | 'silent';

const KEY = 'no-notification-reminder';
const stored = () => { try { return localStorage.getItem(KEY) === 'yes'; } catch { return false; } };
const store = (on: boolean) => { try { if (on) localStorage.setItem(KEY, 'yes'); else localStorage.removeItem(KEY); } catch {} };

let permission = $state<Permission | null>(null);
let dismissed = $state(stored());

function told(now: Permission) {
  permission = now;
  // Once they were allowed, losing them again is worth a new reminder.
  if (now === 'allowed' && dismissed) { dismissed = false; store(false); }
}
const look = () => call<Permission>('notification_permission').then(told).catch(() => {});

export const notifications = () => permission;
/** What the reminder is about, or `null` while there is nothing to remind of. */
export const reminder = () => (dismissed || permission === 'allowed' ? null : permission);
export function dismiss() { dismissed = true; store(true); }
/** macOS asks where it still can. Otherwise its settings open, as only the person can change them there. */
export const allow = () => call<Permission>('allow_notifications').then(told).catch(fail);

export function watch() {
  void look();
  // The person comes back from the settings of macOS.
  addEventListener('focus', () => void look());
}

/** What the button says. */
export const action = (p: Permission) => (p === 'ask' ? 'Allow notifications' : 'Open System Settings');
