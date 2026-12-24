/** The colors are in app.css. None of them is close to the green, amber or red that carry a meaning. */
export const ACCENTS = [['orange', 'Orange'], ['teal', 'Teal'], ['blue', 'Blue'], ['violet', 'Violet'], ['plum', 'Plum'], ['graphite', 'Graphite']] as const;

export const accent = $state({ id: 'orange' as string, name: 'Orange' as string });

function apply() {
  const [id, name] = ACCENTS.find(([id]) => id === localStorage.getItem('accent')) ?? ACCENTS[0];
  Object.assign(accent, { id, name });
  document.documentElement.dataset.accent = id;
}

export function setAccent(id: string) {
  localStorage.setItem('accent', id);
  apply();
}

/** The menu bar window is a window of its own with the same storage, so it follows along. */
export function useAccent() {
  apply();
  addEventListener('storage', apply);
  addEventListener('focus', apply);
}
