import { ask, type Repository } from '../api';

/** What the service knows. `null` until it answered, and with an older service, which knows none. */
let all = $state<Repository[] | null>(null);
const KEY = 'repositories-seen';
let seen = $state<number[]>(JSON.parse(localStorage.getItem(KEY) ?? '[]'));

export const repositories = {
  get all() { return all; },
  load: () => ask<Repository[]>('repositories').then((a) => { all = a; }).catch(() => { all = null; }),
  /** The Overview names one only until the person has looked at it here. Not checking it is a fine decision. */
  see() {
    const ids = (all ?? []).map((r) => r.id);
    if (ids.every((id) => seen.includes(id))) return;
    seen = ids;
    localStorage.setItem(KEY, JSON.stringify(ids));
  },
};
export const open = () => (all ?? []).filter((r) => r.status === 'open' && r.can_be_checked);
export const unseen = () => open().filter((r) => !seen.includes(r.id));
