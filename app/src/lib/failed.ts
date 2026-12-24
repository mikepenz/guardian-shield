import type { Overview } from './api';

/** A program that did not accept the certificate, so that its downloads failed. */
export type Failed = { tool: string; projects: string[]; hosts: string[]; at: number };

/** One entry for each program, the newest first. */
export function failed(entries: Overview['not_set_up']): Failed[] {
  const all = new Map<string, Failed>();
  for (const e of [...entries].sort((a, b) => b.at - a.at)) {
    const tool = e.tool.split(' > ').at(-1) || 'A program';
    const f = all.get(tool) ?? { tool, projects: [], hosts: [], at: e.at };
    if (e.project && !f.projects.includes(e.project)) f.projects.push(e.project);
    if (!f.hosts.includes(e.host)) f.hosts.push(e.host);
    all.set(tool, f);
  }
  return [...all.values()];
}

/** What helps with one kind of program. Each case says itself which program it is about. */
const remedies = [
  { tool: 'container', text: 'It got no certificate. If a script started it, install the container command for scripts below. Image builds and apps from the Dock don’t get one yet.' },
];
export const remedy = (tool: string) => remedies.find((r) => r.tool === tool)?.text ?? 'If it was open before you connected your tools, quit it and start it again.';
