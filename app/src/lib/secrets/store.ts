// Only choices are remembered, never anything that was found. Where storage is refused, they are forgotten.
import type { Vault } from '../api';

const get = (key: string) => { try { return localStorage.getItem(key); } catch { return null; } };
const set = (key: string, value: string) => { try { localStorage.setItem(key, value); } catch {} };

export const vault = (): Vault => (get('secrets-vault') === 'protonpass' ? 'protonpass' : 'onepassword');
export const rememberVault = (v: Vault) => set('secrets-vault', v);
/** The ids of what a person marked as not a secret. */
export function hidden(): string[] {
  try {
    const all: unknown = JSON.parse(get('secrets-hidden') ?? '[]');
    return Array.isArray(all) ? all.filter((id) => typeof id === 'string') : [];
  } catch { return []; }
}
export const rememberHidden = (ids: string[]) => set('secrets-hidden', JSON.stringify(ids));
/** The same for what was found in conversations. */
export function hiddenLeaks(): string[] {
  try {
    const all: unknown = JSON.parse(get('secrets-hidden-leaks') ?? '[]');
    return Array.isArray(all) ? all.filter((id) => typeof id === 'string') : [];
  } catch { return []; }
}
export const rememberHiddenLeaks = (ids: string[]) => set('secrets-hidden-leaks', JSON.stringify(ids));
/** The check before commits is offered once. */
export const offered = () => get('commits-offer') === 'done';
export const rememberOffer = () => set('commits-offer', 'done');
