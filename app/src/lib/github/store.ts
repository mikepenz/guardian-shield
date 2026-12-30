// Only which repositories were picked is remembered, never what was found. Where storage is refused, it is forgotten.
export function picked(): string[] {
  try {
    const all: unknown = JSON.parse(localStorage.getItem('github-picked') ?? '[]');
    return Array.isArray(all) ? all.filter((name) => typeof name === 'string') : [];
  } catch { return []; }
}
export const rememberPicked = (names: string[]) => { try { localStorage.setItem('github-picked', JSON.stringify(names)); } catch {} };
