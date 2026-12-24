// Invented data for the preview build. None of it describes a real package.
import type { Overview } from './api';
const now = Math.floor(Date.now() / 1000), H = 3600, D = 24 * H, base = '/Users/me/Development/';
const held = (ecosystem: string, name: string, version: string, age: number, project: string, more = {}) => ({
  ecosystem, package: name, version, project: base + project, tool: 'zsh > node', at: now - H, published: now - age, allowed_at: now - age + 7 * D,
  asked: true, quiet: false, note: '', used: null, fixes: [], publisher: name.includes(':') ? name.split(':')[0] + ':*' : name, ...more });
const problems = [
  { ecosystem: 'maven', package: 'io.kestrel:kestrel-json', version: '2.14.0', advisory: 'GHSA-xxxx-sample-1', malware: false, severity: 'High', fixed_in: '2.14.3', projects: [base + 'lantern-android', base + 'ferry-api'] },
  { ecosystem: 'cargo', package: 'lattice-serde', version: '0.9.2', advisory: 'GHSA-xxxx-sample-2', malware: false, severity: 'High', fixed_in: '0.9.3', projects: [base + 'tide-cli'] },
  { ecosystem: 'pypi', package: 'fjordpy', version: '3.1.0', advisory: 'GHSA-xxxx-sample-3', malware: false, severity: 'Medium', fixed_in: null, projects: [base + 'survey-notebooks'] },
];
const report = (p: (typeof problems)[number]) => ({ id: p.advisory, summary: 'A crafted document can make the parser read files outside its folder', cves: ['CVE-0000-0000'], malware: false, severity: p.severity, fixed_in: p.fixed_in, url: 'https://example.com' });
const NAMES: Record<string, string> = { maven: 'Gradle', npm: 'npm', cargo: 'Cargo', pypi: 'Python' };
const flag = new URLSearchParams(location.search).get('state');
const overview: Overview = {
  now,
  status: { protection: flag === 'off' ? 'off' : flag === 'offline' ? 'unknown' : 'on', off: flag === 'off', paused_until: flag?.startsWith('paused') ? now + 800 : null, wait_days: 7, packages: 1204, advisories: 275484 },
  lanes: [
    { id: 'maven', name: NAMES.maven, bars: [38, 22, 0, 14, 61, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 47, 112, 38, 52, 19], marks: [{ hour: 20, bad: false }], projects: 2 },
    { id: 'npm', name: NAMES.npm, bars: [0, 0, 0, 0, 0, 74, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 58, 8, 31], marks: [{ hour: 5, bad: true }, { hour: 23, bad: false }], projects: 1 },
    { id: 'cargo', name: NAMES.cargo, bars: [0, 9, 17, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 31, 7], marks: [{ hour: 22, bad: false }], projects: 1 },
    { id: 'pypi', name: NAMES.pypi, bars: Array(24).fill(0), marks: [], projects: 0 },
  ],
  waiting: flag === 'ok' || flag === 'offline' || flag === 'paused-quiet' ? [] : [
    held('npm', 'tidewave-router', '4.2.0', 3 * H, 'harbor-web', { used: '4.1.6' }),
    held('cargo', 'lattice-serde', '0.9.3', 5 * D, 'tide-cli', { used: '0.9.2', fixes: ['GHSA-xxxx-sample-2'], note: 'Updating to clear the lattice-serde advisory in tide-cli.' }),
    held('maven', 'org.lantern.ui:ui', '1.12.1', 2 * D, 'lantern-android', { asked: false, used: '1.12.0' }),
  ],
  blocked: [{ ecosystem: 'npm', package: 'quillbox-logger', version: '1.0.4', project: base + 'harbor-web', tool: 'container', reason: 'malware', advisory: 'MAL-0000-0000', at: now - (flag === 'bad' ? 60 : 19 * H) }],
  not_set_up: [{ tool: 'Studio > java', project: base + 'lantern-android', host: 'repo.maven.apache.org', at: now - H }],
  problems: 3, fixable: 2, malware: [],
  folders: [{ path: base + 'harbor-web-cart', name: '', part_of: base + 'harbor-web', kind: 'worktree' }, { path: '/private/tmp/agent/app', name: 'Upload test', part_of: base + 'harbor-web', kind: 'scratch' }],
};
const day = (i: number) => new Date((now - i * D) * 1000).toLocaleDateString('sv-SE');
/** More states of the details panel: ?details=many, malware, nofix, clean, whole, long or commit. */
function sampleDetails(state: string, c: Record<string, any>) {
  const levels = ['Medium', 'High', 'Unknown', 'Critical', 'Medium', 'High', 'Low', 'Medium', 'High', 'Medium', 'Low', 'Medium'];
  const summaries = ['A crafted pattern with the `ignore` option makes matching take minutes', 'The command line runs names of matched files in a shell when `--cmd` is used', 'A crafted document can make the parser read files outside its folder'];
  const one = (i: number, fixed_in: string | null) => ({ id: `GHSA-xxxx-sample-${i + 1}`, summary: summaries[i % 3], cves: i % 4 === 2 ? [] : i === 1 ? ['CVE-0000-0001', 'CVE-0000-0002'] : ['CVE-0000-0000'], malware: false, severity: levels[i], fixed_in, url: 'https://example.com' });
  const reports = {
    many: levels.map((_, i) => one(i, i % 5 === 4 ? '14.0.6' : '13.0.9')), clean: [],
    malware: [{ ...one(0, null), id: 'MAL-0000-0000', summary: '', cves: [], malware: true, severity: 'Critical' }],
    nofix: [one(2, null)], whole: [one(0, '14.0.6'), one(1, null)],
  }[state] ?? [one(0, '14.0.6')];
  const projects = ['harbor-web', 'lantern-android/tools/release-notes-generator/packages/changelog-site', 'ferry-api', 'tide-cli', 'survey-notebooks'];
  const count = { many: 20, clean: 0, malware: 1 }[state] ?? 2;
  const version = state === 'whole' ? '' : state === 'commit' ? '0.0.0-20240101120000-abcdef123456' : '13.0.7';
  return { ecosystem: c.ecosystem, name: NAMES[c.ecosystem], package: c.package, version, page: 'https://example.com',
    update_to: version && state !== 'nofix' && state !== 'malware' && reports.length ? '14.0.6' : null, reports,
    uses: Array.from({ length: count }, (_, i) => ({ project: i === 6 ? '' : base + projects[(i + 1) % 5] + (i < 5 ? '' : `-${i}`), version: i % 2 ? '13.0.7' : '12.1.0', first: now - 9 * D, last: now - H - i * 7 * H })) };
}
/** A long drop-down list: ?picks=20, or a short one: ?picks=2. */
const MORE = ['café-orders', 'ferry-api', 'survey-notebooks', 'old/harbor-docs', 'release-notes', 'tools/tide-charts', 'atlas-ios', 'beacon-server', 'cove-sdk', 'delta-jobs', 'ember-cli', 'fathom-ui', 'gull-auth', 'inlet-proxy', 'jetty-web', 'keel-build', 'lagoon-data'];
/** Projects whose folder is gone (?state=deleted): one with nothing left, one still in time, one that malware keeps. */
const deleted = ([['old-prototype', 6, []], ['spring-demo', 14, [problems[1]]], ['form-test', -3, [{ ...problems[2], malware: true, severity: 'Critical' }]]] as const).map(([name, days, found]) => (
  { path: base + name, gone: true, kept_until: now + days * D, ecosystems: ['npm'], packages: 40, last: now - 20 * D, problems: [...found] }));
export function answer(name: string, args: Record<string, any>): unknown {
  if (name === 'setup_state') return { service: flag !== 'old', installed: true, trusted: true, extension: flag === 'off' ? 'off' : 'on', login: true, extension_old: false, command: false, fingerprint: true, tools: [
    { name: 'Gradle', file: '/Users/me/.gradle/gradle.properties', lines: ['systemProp.javax.net.ssl.trustStore=/Library/GuardianShield/java-trust.jks'], state: 'change', why: '' },
    { name: 'uv', file: '/Users/me/.config/uv/uv.toml', lines: [], state: 'ready', why: '' }] };
  if (name === 'import_state') return { folders: [], usual: ['/Users/me/Development', '/Users/me/Projects'], at: flag === 'new' ? null : now - 3 * H, projects: 41, packages: 8210, running: false };
  if (name === 'theme') return args.name ?? 'system';
  if (name !== 'ask') return null;
  const c = args.command;
  switch (c.command) {
    case 'overview': return overview;
    case 'packages': if (new URLSearchParams(location.search).get('details') === 'long') return { total: 1, ecosystems: [], projects: [], packages: [{ ecosystem: 'maven', name: NAMES.maven, package: 'org.codehaus.plexus:plexus-utils', version: '13.0.7', projects: [], state: 'ok' }] };
    else return { total: 1204, ecosystems: Object.entries(NAMES).map(([id, name], i) => ({ id, name, n: [640, 402, 131, 31][i] })), projects: ['lantern-android', 'harbor-web', 'tide-cli', ...MORE].slice(0, Number(new URLSearchParams(location.search).get('picks')) || 3).map((p, i) => ({ path: base + p, n: [318, 186, 64][i] ?? 40 - i })), packages: [
      ...problems.map((p, i) => ({ ...p, problems: i === 0 ? 2 : 1, name: NAMES[p.ecosystem], state: 'problem' })),
      { ecosystem: 'npm', name: 'npm', package: 'mapgrid', version: '3.0.1', projects: [base + 'harbor-web'], state: 'ok' },
      { ecosystem: 'pypi', name: 'Python', package: 'gridmason', version: '2.2.0', projects: [], state: 'ok' },
    ].filter((p) => (!c.ecosystem || p.ecosystem === c.ecosystem) && (!c.project || p.projects.includes(c.project)) && (c.state === 'all' || p.state === c.state) && p.package.includes(c.search)) };
    case 'details': {
      const state = new URLSearchParams(location.search).get('details');
      if (state) return sampleDetails(state, c);
      const all = problems.filter((p) => p.package === c.package).map(report);
      return { ecosystem: c.ecosystem, name: NAMES[c.ecosystem], package: c.package, version: c.version, page: 'https://example.com', update_to: c.version ? (all[0]?.fixed_in ?? null) : null, reports: all, uses: [{ project: base + 'lantern-android', version: '2.14.0', first: now - 9 * D, last: now - H }, { project: base + 'ferry-api', version: '2.14.0', first: now - 9 * D, last: now - 3 * D }] };
    }
    case 'advisories': return { more: false, found: problems.filter((p) => p.package.includes(c.search)).map((p, i) => ({ ...report(p), ecosystem: p.ecosystem, name: NAMES[p.ecosystem], package: p.package, affected: i ? [] : [p.version], used: true })) };
    case 'projects': return { projects: ['lantern-android', 'tide-cli', 'harbor-web', 'harbor-web-cart', '/private/tmp/agent/app'].map((n) => (n[0] === '/' ? n : base + n)).map((p, i) => ({ path: p, ecosystems: [NAMES[['maven', 'cargo', 'npm', 'npm', 'npm'][i]]], packages: [318, 64, 186, 181, 12][i], last: now - [5 * H, 3 * D, 2 * H, 9 * D, 60][i], problems: problems.filter((v) => v.projects.includes(p)) })).concat(flag === 'deleted' ? deleted : []) };
    case 'statistics': return { now, step: c.days > 90 ? 'month' : 'day', series: Array.from({ length: 30 }, (_, i) => ({ at: c.days > 90 ? day(i * 30).slice(0, 7) : day(i), ecosystem: 'npm', kind: 'checked', n: i % 7 < 2 ? 12 : 200 + ((i * 97) % 260) })).concat([{ at: day(3), ecosystem: 'maven', kind: 'checked', n: 88 }, { at: day(3), ecosystem: 'npm', kind: 'waited', n: 2 }, { at: day(3), ecosystem: 'npm', kind: 'blocked', n: 1 }]),
      ecosystems: Object.entries(NAMES).map(([id, name], i) => ({ id, name, checked: [4120, 1860, 640, 90][i], first: [210, 96, 40, 9][i], held: [6, 9, 3, 1][i], malware: i === 1 ? 1 : 0, problems: [1, 0, 1, 1][i] })), projects: [{ project: base + 'lantern-android', n: 3180 }, { project: base + 'harbor-web', n: 1860 }] };
    case 'history': return { now, changed_at: null, entries: [
      { id: 3, at: now - 900, actor: 'a person, with a fingerprint', action: 'allow', detail: 'npm mapgrid 3.0.1' },
      { id: 2, at: now - H, actor: 'zsh > claude > guardian', action: 'request', detail: 'cargo lattice-serde 0.9.3: Clears the advisory' },
      { id: 1, at: now - D, actor: 'the service', action: 'start', detail: 'version 0.0.1' }] };
    case 'settings': return { detailed_log: false, fingerprints: null, min_age: 7, block_critical: false, off: false, interval: 3600, keep_deleted: 14, advisories_checked: now - 720, trusted: [{ ecosystem: 'npm', name: 'npm', pattern: '@harbor/*' }], approvals: [{ id: 1, name: 'npm', package: 'mapgrid', version: '3.0.1', expires: null }], registries: [], version: '0.0.1' };
  }
  return { ok: true };
}
