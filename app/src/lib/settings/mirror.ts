import type { Mirror } from '../api';

export const example = (ecosystem: string) => `https://nexus.example.com/repository/${ecosystem === 'pypi' ? 'pypi/simple' : ecosystem}`;

/** What is wrong with an address, or nothing. The service checks it again. */
export function addressProblem(text: string): string {
  if (!text) return 'Enter the address of the mirror.';
  if (!/^https:\/\//i.test(text)) return 'The address has to start with https://';
  if (/[?#]/.test(text)) return 'Leave out ? and # and what follows them.';
  if (/^https:\/\/[^/]*@/i.test(text)) return 'Leave the user name out of the address. Choose it under “Sign-in”.';
  return /\s/.test(text) || !server(text) ? 'This is not an address.' : '';
}

/** The server of an address, as written, which is how the service compares it. A saved token or password only ever goes to the one it was entered for. */
export function server(url: string): string {
  try { new URL(url); } catch { return ''; }
  return url.split('/')[2] ?? '';
}

export const secretName = (login: Mirror['login']) => (login === 'token' ? 'token' : 'password');

export const signIn = (m: Mirror) => (m.login === 'token' ? 'with a token' : m.login === 'password' ? `as ${m.user}` : 'without signing in');

/** The service answers in words that may start small and end without a full stop. */
export const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1) + (/[.!?]$/.test(text) ? '' : '.');
