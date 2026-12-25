import type { Overview } from './api';

/** A program that did not accept the certificate, so that its downloads failed. */
export type Failed = { tool: string; /** As the service knows it, which is empty if it couldn’t tell. */ program: string; projects: string[]; hosts: string[]; at: number };

/** One entry for each program, the newest first. */
export function failed(entries: Overview['not_set_up']): Failed[] {
  const all = new Map<string, Failed>();
  for (const e of [...entries].sort((a, b) => b.at - a.at)) {
    const program = e.tool.split(' > ').at(-1) ?? '';
    const tool = program || 'A program';
    const f = all.get(tool) ?? { tool, program, projects: [], hosts: [], at: e.at };
    if (e.project && !f.projects.includes(e.project)) f.projects.push(e.project);
    if (!f.hosts.includes(e.host)) f.hosts.push(e.host);
    all.set(tool, f);
  }
  return [...all.values()];
}

/** What helps with one kind of program. Each case says itself which programs it is about. */
interface Remedy { tools: string[]; text: string; steps: string[]; command?: string }

const BUNDLE = '/Library/GuardianShield/trust/bundle.pem';
const RESTART = 'If it was open before you connected your tools, quit it and start it again.';
const remedies: Remedy[] = [
  { tools: ['container'], text: 'It got no certificate. Image builds and apps from the Dock don’t get one yet.',
    steps: ['Install the container command for scripts, under In the terminal.', 'Open a new terminal and run your script or command again.'] },
  { tools: ['java'], text: RESTART,
    steps: ['Connect Gradle and Maven under Your tools.', 'Stop Gradle’s background process, which still has the old settings. Then build again.', 'Another Java program needs our list as its trust store: /Library/GuardianShield/java-trust.jks'],
    command: './gradlew --stop' },
  { tools: ['node', 'npm', 'npx', 'pnpm', 'yarn', 'bun', 'claude'], text: RESTART,
    steps: ['Connect Node and containers under Your tools.', 'Quit the program, open a new terminal and start it again.'] },
  { tools: ['cargo'], text: 'It asks macOS which certificates to trust, which a program in a sandbox may not be able to do.',
    steps: ['Run the command again outside of the sandbox.', 'If it has to run inside, give it the list of certificates.'], command: `export CARGO_HTTP_CAINFO=${BUNDLE}` },
  { tools: ['curl'], text: 'A curl from Homebrew, or one in a sandbox, may read its own list of certificates.',
    steps: ['Give it the list with ours, then run it again.'], command: `export CURL_CA_BUNDLE=${BUNDLE}` },
  { tools: ['python', 'python3', 'pip', 'pip3', 'poetry'], text: 'Python reads its own list of certificates.',
    steps: ['Give it the list with ours, then run it again.'], command: `export SSL_CERT_FILE=${BUNDLE} PIP_CERT=${BUNDLE} REQUESTS_CA_BUNDLE=${BUNDLE}` },
];
const other: Remedy = { tools: [], text: RESTART, steps: ['Quit the program and start it again.', 'If it still fails, it reads its own list of certificates. Look in its settings for one, and give it this file.'], command: BUNDLE };
export const remedy = (tool: string) => remedies.find((r) => r.tools.includes(tool)) ?? other;
