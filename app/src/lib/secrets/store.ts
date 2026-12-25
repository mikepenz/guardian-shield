// Only choices are remembered, never anything that was found. Where storage is refused, they are forgotten.
import type { Vault } from '../api';

const get = (key: string) => { try { return localStorage.getItem(key); } catch { return null; } };
const set = (key: string, value: string) => { try { localStorage.setItem(key, value); } catch {} };

/** A person asked for a look once, so the screen may look by itself from then on. */
export const looked = () => get('secrets-looked') === 'yes';
export const rememberLooked = () => set('secrets-looked', 'yes');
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
/** The check before commits is offered once. */
export const offered = () => get('commits-offer') === 'done';
export const rememberOffer = () => set('commits-offer', 'done');
