import type { Mode, Setup } from '../api';

/** The mode that is in use. An older app does not tell, and has the certificate. */
export const modeOf = (s: Setup | null): Mode => s?.mode ?? 'certificate';
/** Tools ask a server on this Mac, and macOS trusts nothing of ours. */
export const served = (s: Setup | null) => modeOf(s) !== 'certificate';
/** What tools are told, without the scheme: `127.0.0.1:23456`. */
export const where = (address: string | null | undefined) => (address ?? '').replace(/^https?:\/\//, '');
/** What tools are told, as a person says it. */
export const asks = (s: Setup | null) => (s?.address ? `tools ask ${where(s.address)}` : 'tools ask the server on this Mac');

/** What stops working while tools ask the server on this Mac. Only what the build does, see docs/mirror-mode.md. */
export interface Loss { id: string; title: string; text: string }
export const losses = (mode: Mode): Loss[] => [
  { id: 'publish', title: 'Publishing', text: 'npm publish, cargo publish and the like are closed. The server only hands out packages.' },
  { id: 'others', title: 'Tools that are not set up for it', text: 'They can’t download until you let their kind go to the registry directly.' },
  { id: 'private', title: 'Private npm packages', text: mode === 'local-plain'
    ? 'Your login is never passed on without https, so they fail.'
    : 'npm sends its login only to npmjs.com. Add it for the server’s address.' },
  { id: 'added', title: 'Repositories you added', text: 'They are not checked. Their downloads go through unchecked, as before.' },
];

/** What a switch to this mode is called in a button. */
export const label: Record<Mode, string> = {
  certificate: 'A certificate that macOS trusts',
  local: 'A server on this Mac',
  'local-plain': 'A server on this Mac, without https',
};
