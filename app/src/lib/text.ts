const MINUTE = 60, HOUR = 3600, DAY = 86_400;

export const plural = (n: number, one: string, many = one + 's') => `${n.toLocaleString('en-US')} ${n === 1 ? one : many}`;
const WORDS = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine'];
export const words = (n: number, one: string, many = one + 's') => `${WORDS[n] ?? n.toLocaleString('en-US')} ${n === 1 ? one : many}`;

export function span(seconds: number): string {
  const s = Math.max(0, seconds);
  if (s < HOUR) return plural(Math.max(1, Math.round(s / MINUTE)), 'minute');
  if (s < 2 * DAY) return plural(Math.round(s / HOUR), 'hour');
  return plural(Math.round(s / DAY), 'day');
}
export const ago = (at: number, now: number) => (now - at < MINUTE ? 'just now' : `${span(now - at)} ago`);
export const clock = (at: number) => new Date(at * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
export const moment = (at: number, now: number) => (now - at < 20 * HOUR ? clock(at) : new Date(at * 1000).toLocaleString([], { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }));
/** The folder name is what people call a project. */
export const folder = (path: string) => path.split('/').filter(Boolean).pop() ?? '';
export const home = (path: string) => path.replace(/^\/Users\/[^/]+/, '~');
/** Shells only pass a command on. What is left says who started it. */
export function chain(tool: string): string[] {
  const all = tool.split(' > ').filter(Boolean), told = all.filter((t, i) => !/^-?(login|zsh|bash|sh|fish|env|sudo)$/.test(t) && t !== all[i - 1]);
  return told.length ? told : all.slice(-1);
}
export const tone = (p: { malware?: boolean; severity?: string }) => (p.malware || p.severity === 'Critical' || p.severity === 'High' ? 'bad' : p.severity === 'Unknown' ? '' : 'held');
export const names = (paths: string[]) => paths.map(folder).filter(Boolean).join(', ') || 'No project known';
