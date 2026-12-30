// The list of repositories and the picks are remembered, never what was found. Where storage is refused, both are
// forgotten.
import type { GitHubRepository } from '../api';

/** The list as GitHub gave it, and when, in seconds. */
export interface Listed { at: number; repos: GitHubRepository[] }

export function listed(): Listed | null {
  try {
    const { at, repos } = JSON.parse(localStorage.getItem('github-repositories') ?? 'null') ?? {};
    return typeof at === 'number' && Array.isArray(repos) && repos.every((r) => typeof r?.name === 'string' && r.name.includes('/')) ? { at, repos } : null;
  } catch { return null; }
}
export const rememberListed = (list: Listed) => { try { localStorage.setItem('github-repositories', JSON.stringify(list)); } catch {} };

export function picked(): string[] {
  try {
    const all: unknown = JSON.parse(localStorage.getItem('github-picked') ?? '[]');
    return Array.isArray(all) ? all.filter((name) => typeof name === 'string') : [];
  } catch { return []; }
}
export const rememberPicked = (names: string[]) => { try { localStorage.setItem('github-picked', JSON.stringify(names)); } catch {} };
