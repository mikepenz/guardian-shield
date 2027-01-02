// Invented data for the preview build. None of it describes a real package.
import type { Overview } from './api';
import * as how from './mode/sample';
import { start } from './start/sample';
import { checks, fix, posture } from './mac/sample';
import * as hit from './hit/sample';
import { conversations, removeLeak, secrets } from './secrets/sample';
import * as github from './github/sample';
import * as commitCheck from './secrets/commits-sample';
const now = Math.floor(Date.now() / 1000), H = 3600, D = 24 * H, base = '/Users/me/Development/';
const day = (i: number) => new Date((now - i * D) * 1000).toLocaleDateString('sv-SE');
const held = (ecosystem: string, name: string, version: string, age: number, project: string, more = {}) => ({
  ecosystem, package: name, version, project: base + project, tool: 'zsh > node', at: now - H, published: now - age, allowed_at: now - age + 7 * D,
  asked: true, quiet: false, note: '', used: null, fixes: [], publisher: name.includes(':') ? name.split(':')[0] + ':*' : name, ...more });
const found = (n: number, ecosystem: string, name: string, version: string, severity: string, fixed_in: string | null, projects: string[], malware = false) => (
  { ecosystem, package: name, version, advisory: `${malware ? 'MAL' : 'GHSA'}-xxxx-sample-${n}`, malware, severity, fixed_in, projects: projects.map((p) => (p[0] === '/' ? p : base + p)) });
const AGENT = '/private/tmp/agent/app';
const problems = [
  found(1, 'maven', 'io.kestrel:kestrel-json', '2.14.0', 'High', '2.14.3', ['lantern-android', 'ferry-api']),
  found(2, 'cargo', 'lattice-serde', '0.9.2', 'High', '0.9.3', ['tide-cli']),
  { ...found(3, 'pypi', 'fjordpy', '3.1.0', 'Medium', null, ['survey-notebooks']), exploited: true },
  found(4, 'npm', 'marrow-template', '2.0.4', 'Critical', '2.0.9', ['harbor-web', 'harbor-web-cart']),
  found(5, 'npm', 'pebble-colors', '1.4.0', 'Low', '1.4.1', ['harbor-web', 'harbor-web-cart']),
  found(6, 'npm', 'drift-queue', '0.3.0', 'Unknown', null, [AGENT]),
  found(7, 'maven', 'org.quartzite:lock', '5.1.0', 'Medium', '5.2.0', ['lantern-android']),
  found(8, 'npm', 'pebble-colors', '1.3.0', 'Low', '1.4.1', [AGENT]),
  found(9, 'swift', 'github.com/quietfold/fjord-net', '1.2.0', 'High', '1.2.4', ['lantern-ios']),
];
/** What was marked as not relevant. ?marked starts with some. Kept until the page is loaded again. */
/** The projects that were archived in this preview. */
const setAside = new Set<string>();
let marks: { project: string; ecosystem: string; package: string; advisory: string; reason: string }[] = new URLSearchParams(location.search).has('marked') ? [
  { project: base + 'harbor-web', ecosystem: 'npm', package: 'pebble-colors', advisory: 'GHSA-xxxx-sample-5', reason: 'Only used while building' },
  { project: base + 'lantern-android', ecosystem: 'maven', package: 'org.quartzite:lock', advisory: 'GHSA-xxxx-sample-7', reason: 'The lock is only taken by the release script on the build server, which nobody can reach from outside and which runs on our own files' },
  { project: base + 'lantern-android', ecosystem: 'maven', package: 'io.kestrel:kestrel-json', advisory: 'GHSA-xxxx-sample-1', reason: 'The affected part isn’t used' },
] : [];
/** Parts the problems of a folder into those that count and those that were marked, in it or in the project it belongs to. */
function judged<T extends { ecosystem: string; package: string; advisory: string; malware: boolean }>(path: string, all: T[]) {
  const owners = [path, overview.folders!.find((f) => f.path === path)?.part_of];
  const mark = (v: T) => (v.malware ? undefined : marks.find((m) => owners.includes(m.project) && m.ecosystem === v.ecosystem && m.package === v.package && m.advisory === v.advisory));
  return { problems: all.filter((v) => !mark(v)), not_relevant: all.flatMap((v) => { const m = mark(v); return m ? [{ ...v, reason: m.reason, from: m.project }] : []; }) };
}
const alerting = { feeds: [{ id: 'pwnwatch', name: 'pwn.watch', what: 'Attacks, breaches and problems in software people run. Asked for every hour.', on: true, checked: now - 720 }, { id: 'hibp', name: 'Have I Been Pwned', what: 'Services whose accounts were leaked. Asked for once a day.', on: true, checked: now - 3 * H }], words: ['Quietfold', 'npm'], list_min: 3, rest_min: 0 };
const piece = (kind: string, i: number, severity: string, subject: string, title: string, listed: string | null = null) => ({ feed: kind === 'accounts' ? 'hibp' : 'pwnwatch', source: kind === 'accounts' ? 'Have I Been Pwned' : 'pwn.watch', kind, key: `${i} ${subject}`, day: day(i), severity, subject, title, summary: 'Made up for this preview. What happened, and who it matters to, in two sentences.', url: 'https://example.com', listed });
const sampleNews = [
  piece('supply-chain', 0, 'Critical', 'tide-kit on npm', 'A hijacked release reads tokens during install', 'npm'),
  piece('breach', 0, 'High', 'Saltmarsh Bank', 'Online banking paused after data access'),
  piece('software', 0, 'High', 'Quietfold Print Server', 'Anyone who can reach the server can run programs on it', 'Quietfold'),
  piece('software', 0, 'Critical', 'Relay Proxy', 'A login check can be skipped'),
  piece('accounts', 1, 'Unknown', 'Inkwell Forum', '327,296 accounts leaked'),
  piece('supply-chain', 1, 'High', 'fjord-colors on PyPI', 'Releases run a hidden program'),
  piece('software', 1, 'High', 'Harbor Wiki', 'Reads files outside its folder'),
];
/** What the last days brought. `all` adds an ecosystem that nothing here is from, `every` the lower ratings. */
function sampleFeed(c: Record<string, any>) {
  const row = (ecosystem: string, name: string, severity: string, summary: string, more = 0) =>
    ({ ecosystem, name: NAMES[ecosystem], package: name, advisory: 'GHSA-aaaa-bbbb-cccc', summary, severity, exploited: false, more });
  const today = [row('npm', 'quietfold-router', 'Critical', 'A crafted path runs code on the server', 1), row('npm', 'tide-markup', 'High', 'Script in a comment is not escaped'),
    row('cargo', 'lantern-parse', 'High', 'A deeply nested input ends the program'), ...(c.all ? [row('composer', 'harbor/forms', 'Critical', 'Anyone can upload a program')] : []),
    ...(c.every ? [row('npm', 'fjord-colors', 'Low', 'A slow pattern on long input')] : [])];
  const before = ['inkwell', 'mapgrid-core', 'shoreline', 'brightpath', 'saltmarsh', 'deepwell', 'kestrel-io'].map((n) => row('npm', n, 'High', 'Reads files outside its folder'));
  const you = problems.filter((p) => !c.ecosystem || p.ecosystem === c.ecosystem).slice(0, 2)
    .map((p) => ({ ...report(p), ecosystem: p.ecosystem, name: NAMES[p.ecosystem], package: p.package, version: p.version, advisory: p.advisory, projects: p.projects }));
  const keep = (rows: ReturnType<typeof row>[]) => rows.filter((r) => !c.ecosystem || r.ecosystem === c.ecosystem);
  const on = (n: (typeof sampleNews)[number]) => (c.every || n.kind === 'accounts' || n.severity !== 'Low');
  const of = (i: number) => sampleNews.filter((n) => n.day === day(i) && on(n));
  return { today: day(0), yesterday: day(1), all: !!c.all, checked: now - 720, older: 2, you, listed: sampleNews.filter((n) => n.listed), words: alerting.words, feeds: alerting.feeds.filter((f) => f.on), days: [
    { day: day(0), news: of(0), rows: keep(today), not_shown: 0, hidden: c.every ? 0 : 3, malware: [{ ecosystem: 'npm', name: 'npm', n: 9, some: ['mapgrld', 'tide-markupp', 'quietfold-cli-tool'] }], exploited: [] },
    { day: day(1), news: of(1), rows: keep(before), not_shown: 0, hidden: c.every ? 0 : 6, malware: [], exploited: c.ecosystem ? [] : [{ cve: 'CVE-0000-0001', vendor: 'Quietfold', product: 'Print Server', name: 'Anyone who can reach the server can run programs on it', url: 'https://example.com' }] },
  ] };
}
const report = (p: (typeof problems)[number]) => ({ id: p.advisory, summary: 'A crafted document can make the parser read files outside its folder', cves: ['CVE-0000-0000'], malware: false, severity: p.severity, fixed_in: p.fixed_in, url: 'https://example.com', exploited: 'exploited' in p, text: '## Impact\n\nA document can name files **outside** the folder it is in, and the parser reads them.\n\n## Patches\n\nUpdate to the fixed version.' });
const NAMES: Record<string, string> = { maven: 'Gradle', npm: 'npm', cargo: 'Cargo', pypi: 'Python', go: 'Go', nuget: 'NuGet', pub: 'Dart', cran: 'R', hex: 'Hex', hackage: 'Haskell', composer: 'PHP', homebrew: 'Homebrew', rubygems: 'Ruby', swift: 'Swift' };
/** Those with downloads that pass through, which is all but Swift. */
const PASSING = Object.entries(NAMES).filter(([id]) => id !== 'swift');
const flag = new URLSearchParams(location.search).get('state');
/** Apps, which are only compared afterwards. `?state=differs` has one that is not the listed file. */
const apps = ([['cask/tidepad', '2.4.1', 'matches'], ['cask/inkwell-studio', 'latest', 'no-checksum'], ['cask/fjord', '7.0,881', 'unchecked'], ...(flag === 'differs' ? [['cask/lanternshot', '5.3.1', 'differs'] as const] : [])] as const)
  .map(([name, version, check]) => ({ ecosystem: 'homebrew', name: 'Homebrew', package: name as string, version: version as string, projects: [] as string[], state: 'ok' as const, check }));
/** Swift packages, which are only looked at in lockfiles. `?state=moved` has a version that stands for another commit. */
const moved = { ecosystem: 'swift', name: 'Swift', package: 'github.com/quietfold/lantern-kit', version: '2.4.1' };
const commits = ['4e21a09c1f0b7a35d8e2c6b9a4f1d0e7c3b58a12', 'b07f3d5e8a9c2146f0d3b7e5a1c8924d6f3e0b77'];
let fine: string | null = null;
const moves = () => (flag === 'moved' && !fine ? [moved] : []);
const swift = ([[moved.package, moved.version], ['github.com/quietfold/tide-log', 'branch main @ 9c14e07']] as const)
  .map(([name, version]) => ({ ecosystem: 'swift', name: 'Swift', package: name, version, projects: [base + 'lantern-ios'], state: 'ok' as const, moved: name === moved.package && flag === 'moved', unversioned: version.includes(' ') }));
function swiftDetails(c: Record<string, any>) {
  const all = problems.filter((p) => p.package === c.package).map(report);
  return { ecosystem: 'swift', name: 'Swift', package: c.package, version: c.version, page: 'https://example.com', update_to: all[0]?.fixed_in ?? null, reports: all, not_relevant: [], outside: true, check: null,
    versioned: !c.version.includes(' '),
    moved: c.package === moved.package && flag === 'moved' ? { open: !fine, sights: [
      { stands_for: commits[0], seen: now - 34 * D, projects: [base + 'lantern-ios', base + 'harbor-ios'], fine: null },
      { stands_for: commits[1], seen: now - 2 * H, projects: [base + 'tide-ios'], fine, compare: 'https://github.com/quietfold/lantern-kit/compare/' + commits.join('...') }] } : null,
    uses: [{ project: base + 'lantern-ios', version: c.version, first: now - 34 * D, last: now - H }] };
}
const overview: Overview = {
  now,
  status: { protection: flag === 'off' ? 'off' : flag === 'offline' ? 'unknown' : 'on', off: flag === 'off', paused_until: flag?.startsWith('paused') ? now + 800 : null, wait_days: 7, packages: 1204, advisories: 275484 },
  bytes: 1_284_000_000,
  lanes: [
    { id: 'maven', name: NAMES.maven, bars: [38, 22, 0, 14, 61, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 47, 112, 38, 52, 19], marks: [{ hour: 20, bad: false }], projects: 2 },
    { id: 'npm', name: NAMES.npm, bars: [0, 0, 0, 0, 0, 74, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 58, 8, 31], marks: [{ hour: 5, bad: true }, { hour: 23, bad: false }], projects: 1 },
    { id: 'cargo', name: NAMES.cargo, bars: [0, 9, 17, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 31, 7], marks: [{ hour: 22, bad: false }], projects: 1 },
    { id: 'pypi', name: NAMES.pypi, bars: Array(24).fill(0), marks: [], projects: 0 },
    { id: 'homebrew', name: NAMES.homebrew, bars: [...Array(21).fill(0), 5, 0, 0], marks: [], projects: 0 },
    { id: 'rubygems', name: NAMES.rubygems, bars: Array(24).fill(0), marks: [], projects: 0 },
  ],
  waiting: flag === 'ok' || flag === 'offline' || flag === 'paused-quiet' ? [] : [
    held('npm', 'tidewave-router', '4.2.0', 3 * H, 'harbor-web', { used: '4.1.6', ...(flag === 'hold' ? { held_until: now + 55 } : {}) }),
    held('cargo', 'lattice-serde', '0.9.3', 5 * D, 'tide-cli', { used: '0.9.2', fixes: ['GHSA-xxxx-sample-2'], note: 'Updating to clear the lattice-serde advisory in tide-cli.' }),
    ...(flag === 'strict' ? [held('npm', 'quietfold', '0.4.0', 90 * D, 'harbor-web', { allowed_at: null, why: 'unsigned' }), held('maven', 'org.quietfold:lantern', '2.4.1', 60 * D, 'harbor-web', { allowed_at: null, why: 'other-signer', publisher: 'org.quietfold:*' })] : []),
    held('maven', 'org.lantern.ui:ui', '1.12.1', 2 * D, 'lantern-android', { asked: false, used: '1.12.0' }),
  ],
  blocked: [...(flag === 'stopped' ? [{ ecosystem: 'maven', package: 'org.quartzite:crypto', version: '1.80.2', project: base + 'lantern-android', tool: 'Gradle', reason: 'vulnerable', advisory: 'GHSA-xxxx-sample-8', at: now - 90 }] : []), { ecosystem: 'npm', package: 'quillbox-logger', version: '1.0.4', project: base + 'harbor-web', tool: 'container', reason: 'malware', advisory: 'MAL-0000-0000', at: now - (flag === 'bad' ? 60 : 19 * H) }],
  not_set_up: [{ tool: 'Studio > java', project: base + 'lantern-android', host: 'repo.maven.apache.org', at: now - H }],
  problems: problems.length, fixable: problems.filter((v) => v.fixed_in).length, malware: flag === 'hit' ? [found(0, 'npm', 'quillbox-logger', '1.0.4', 'Critical', null, ['harbor-web'], true)] : [],
  incident: flag === 'hit' ? hit.incident : null,
  revoke_warning: flag === 'hit' ? 'Revoke tokens that may have been stolen. If you can, remove the malware first: some malware watches a stolen token and runs a destructive command once it is revoked.' : null,
  differing: apps.filter((a) => a.check === 'differs'),
  moved: moves(),
  folders: [{ path: base + 'harbor-web-cart', name: '', part_of: base + 'harbor-web', kind: 'worktree' }, { path: '/private/tmp/agent/app', name: 'Upload test', part_of: base + 'harbor-web', kind: 'scratch' }],
};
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
  // ?uses=0 or ?uses=1 for a version that no project or only one is known to use.
  const limit = new URLSearchParams(location.search).get('uses');
  return { ecosystem: c.ecosystem, name: NAMES[c.ecosystem], package: c.package, version, page: 'https://example.com',
    not_relevant: marks.filter((m) => m.ecosystem === c.ecosystem && m.package === c.package),
    update_to: version && state !== 'nofix' && state !== 'malware' && reports.length ? '14.0.6' : null, reports,
    uses: Array.from({ length: limit === null ? count : Number(limit) }, (_, i) => ({ project: i === 6 ? '' : base + projects[(i + 1) % 5] + (i < 5 ? '' : `-${i}`), version: i % 2 ? '13.0.7' : '12.1.0', first: now - 9 * D, last: now - H - i * 7 * H })) };
}
/** A long drop-down list: ?picks=20, or a short one: ?picks=2. */
const MORE = ['café-orders', 'ferry-api', 'survey-notebooks', 'old/harbor-docs', 'release-notes', 'tools/tide-charts', 'atlas-ios', 'beacon-server', 'cove-sdk', 'delta-jobs', 'ember-cli', 'fathom-ui', 'gull-auth', 'inlet-proxy', 'jetty-web', 'keel-build', 'lagoon-data'];
/** Projects whose folder is gone (?state=deleted): one with nothing left, one still in time, one that malware keeps. */
const deleted = ([['old-prototype', 6, []], ['spring-demo', 14, [problems[1]]], ['form-test', -3, [{ ...problems[2], malware: true, severity: 'Critical' }]]] as const).map(([name, days, found]) => (
  { path: base + name, gone: true, kept_until: now + days * D, ecosystems: ['npm'], packages: 40, last: now - 20 * D, problems: [...found] }));
/** Many projects with all kinds of problems and long names: ?projects=60 */
function many(n: number) {
  const levels = ['Unknown', 'Low', 'Medium', 'High', 'Critical'];
  return Array.from({ length: Math.max(0, n - 5) }, (_, i) => {
    const path = base + (i === 3 ? 'release-notes-generator-for-the-whole-mobile-organisation' : i === 40 ? 'org.lantern.internal.experiments.checkout/a-very-long-folder-name-without-any-break-in-it-at-all' : `${MORE[i % MORE.length]}-${i + 1}`);
    const count = i === 9 ? 38 : i % 4 === 3 ? 0 : (i % 5) + 1;
    const all = Array.from({ length: count }, (_, k) => found(100 + i * 50 + k, 'npm', `sample-package-${k + 1}`, '1.0.0', levels[(i * 3 + k * (i % 3)) % (i % 7 === 2 ? 2 : i % 7 === 5 ? 3 : 5)], k % 3 === 2 ? null : '1.0.1', [path], (i === 9 && k === 0) || (i === 46 && k === 0)));
    return { path, ecosystems: ['npm'], packages: 20 + i * 3, last: now - (i + 1) * 7 * H, problems: all };
  });
}
/** Other repositories: ?state=repositories has all kinds, ?state=old an older service. An address with "cancel" acts as a declined window. */
const repositories = ([['maven', 'JitPack', 'https://jitpack.example', 'open', ['harbor-android', 'lantern-android', 'tide-cli', 'ferry-api']], ['npm', 'npm', 'https://npm.example.com/repository/team', 'checked', ['harbor-web']],
  ['maven', 'Maven', 'http://nexus.example.net:8081/repository/maven-releases', 'refused', ['lantern-android']], ['maven', 'Maven', 'http://builds.example.org/a-long-name/for-a-repository/that-somebody-set-up-years-ago/snapshots', 'unsafe', []], ['pypi', 'Python', 'https://10.0.0.12/simple', 'open', ['survey-notebooks']], ['npm', 'npm', 'https://[fe80::12]/npm', 'open', ['tide-cli']]] as [string, string, string, string, string[]][])
  .map(([ecosystem, , address, status, places], i) => ({ id: i + 1, ecosystem, name: NAMES[ecosystem], address, host: new URL(address).hostname, status, can_be_checked: status === 'checked' || (status === 'open' && !address.includes('[')), allowed: status === 'unsafe', waits: true, places: places.map((p) => base + p) }));
/** Registries and their mirrors: ?state=mirrors starts with three. Kept until the page is loaded again.
 *  An address with "offline" or "locked" in it saves with a warning, one with "cancel" acts as a cancelled fingerprint. */
const mirrors = ([['npm', 'registry.npmjs.org', 'npm'], ['cargo', 'index.crates.io', 'crates.io'], ['pypi', 'pypi.org', 'PyPI'],
  ['maven', 'repo.maven.apache.org', 'Maven Central'], ['maven', 'dl.google.com', 'Google Maven'], ['maven', 'plugins.gradle.org', 'Gradle plugins']] as const)
  .map(([ecosystem, registry, name]) => ({ ecosystem, registry, name, url: null as string | null, login: 'none', user: '', error: null as string | null }));
if (flag === 'mirrors') {
  Object.assign(mirrors[0], { url: 'https://nexus.example.com/repository/npm', login: 'token' });
  Object.assign(mirrors[2], { url: 'https://nexus.example.com/repository/pypi/simple', login: 'token', error: 'The saved login is gone from the keychain. Enter it again.' });
  Object.assign(mirrors[3], { url: 'https://nexus.example.com/repository/maven-central', login: 'password', user: 'ci-reader' });
}
function setMirror({ registry, url, login }: Record<string, any>) {
  if (url?.includes('cancel')) throw 'cancelled';
  const m = mirrors.find((x) => x.registry === registry)!;
  if (!url) Object.assign(m, { url, login: 'none', user: '', error: null });
  else Object.assign(m, { url, error: null }, login.kind === 'keep' ? {} : { login: login.kind, user: login.user ?? '' });
  return { ok: true, warning: url?.includes('offline') ? 'the mirror did not answer' : url?.includes('locked') ? 'the mirror refused access (401 Unauthorized)' : null };
}
export function answer(name: string, args: Record<string, any>): unknown {
  const first = start(name, args) ?? how.answer(name, args);
  if (first !== undefined) return first;
  if (name === 'setup_state') return { service: flag !== 'old', installed: true, trusted: true, ...how.setup(), extension: flag === 'off' ? 'off' : 'on', login: true, extension_old: false, command: false, container: false, fingerprint: flag !== 'no-touch', tools: [
    { name: 'Gradle', file: '/Users/me/.gradle/gradle.properties', lines: ['systemProp.javax.net.ssl.trustStore=/Library/GuardianShield/java-trust.jks'], state: 'change', why: '' },
    { name: 'uv', file: '/Users/me/.config/uv/uv.toml', lines: [], state: 'ready', why: '' }, ...how.serverTools('ready')] };
  if (name === 'check_repositories') {
    if (args.ids.includes(5)) throw 'distrusted 10.0.0.12';
    for (const r of repositories) if (r.can_be_checked) r.status = args.ids.includes(r.id) ? 'checked' : 'open';
    return null;
  }
  if (name === 'report') return 'Guardian Shield 0.0.1\nmacOS 27.2, aarch64\n\nSetup\n  service: true\n  extension: on\n  Gradle: ready\n\nService log\n  2026-12-24T14:13:49 WARN guardian_proxy::engine: a request failed: could not use registry.npmjs.org: the registry did not answer ecosystem="npm"';
  if (name === 'uninstall') return { left: flag === 'left' ? ['certificate', 'extension', 'login', 'skill'] : [] };
  if (name === 'checks') return checks(flag);
  if (name === 'apply_fix') return fix(args.id);
  if (name === 'early') return args.ecosystem === 'cargo' ? [{ tool: 'Cargo', file: null, code: `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update ${args.package} --precise ${args.version}`, note: 'A later cargo update without a name goes back to the older version until the wait is over.' }]
    : args.ecosystem === 'npm' ? [{ tool: 'npm', file: null, code: `npm install ${args.package}@${args.version} --min-release-age-exclude=${args.package}`, note: 'It becomes a direct dependency of the project.' }, { tool: 'pnpm', file: 'pnpm-workspace.yaml', code: `minimumReleaseAgeExclude:\n  - '${args.package}@${args.version}'`, note: 'Then add or update it as usual. It is only about this version, so it can stay.' }] : [];
  if (name === 'secrets') return secrets(flag);
  if (name === 'am_i_hit') return hit.check(flag);
  if (name === 'within_reach') return hit.reach;
  if (name === 'conversation_secrets') return conversations(flag);
  if (name === 'remove_conversation_secret') return removeLeak(args.id);
  if (name === 'claude_terminals') return ['rex'];
  if (name === 'github_repositories') return github.repositories(flag);
  if (name === 'github_audit') return github.audit(args.repository);
  if (name === 'commit_check') return commitCheck.check();
  if (name === 'set_commit_check') return commitCheck.set(args as { on: boolean; strict: boolean; named: boolean });
  if (name === 'skill_state') return (flag === 'no-agents' ? [] : [['Claude Code', '.claude'], ['Codex', '.agents']]).map(([agent, f]) => ({ agent, file: `/Users/me/${f}/skills/guardian-shield/SKILL.md`, state: flag === 'new' ? 'missing' : 'ready' }));
  if (name === 'import_state') return { folders: [], usual: ['/Users/me/Development', '/Users/me/Projects'], at: flag === 'new' ? null : now - 3 * H, projects: 41, packages: 8210, running: false };
  if (name === 'theme') return args.name ?? 'system';
  // `?notifications=denied` and the like show the reminder.
  if (name === 'notification_permission' || name === 'allow_notifications') return new URLSearchParams(location.search).get('notifications') ?? 'allowed';
  if (name !== 'ask') return null;
  const c = args.command;
  switch (c.command) {
    case 'overview': return { ...overview, status: { ...overview.status, ...how.status() } };
    case 'commits': case 'allow-secret': case 'disallow-secret': case 'dismiss-stopped': return commitCheck.commits(c.command, c);
    case 'posture': return posture(flag);
    case 'mirrors': return mirrors.map((m) => ({ ...m }));
    case 'repositories': if (flag === 'old') throw 'unknown variant `repositories`';
      return flag === 'repositories' ? repositories.map((r) => ({ ...r })) : [];
    case 'allow-repository': { const r = repositories.find((x) => x.id === c.id)!; Object.assign(r, { allowed: c.on, status: c.on ? 'unsafe' : 'refused' }); return { ok: true }; }
    case 'repository-waits': repositories.find((x) => x.id === c.id)!.waits = c.on; return { ok: true };
    case 'set-mirror': return setMirror(c);
    case 'packages': if (new URLSearchParams(location.search).get('details') === 'long') return { total: 1, ecosystems: [], projects: [], packages: [{ ecosystem: 'maven', name: NAMES.maven, package: 'org.codehaus.plexus:plexus-utils', version: '13.0.7', projects: [], state: 'ok' }] };
    else return { total: 1204, ecosystems: Object.entries(NAMES).map(([id, name], i) => ({ id, name, n: [640, 402, 131, 31, 12, 4, 26][i] })), projects: ['lantern-android', 'harbor-web', 'tide-cli', ...MORE].slice(0, Number(new URLSearchParams(location.search).get('picks')) || 3).map((p, i) => ({ path: base + p, n: [318, 186, 64][i] ?? 40 - i })), packages: [
      ...problems.map((p, i) => ({ ...p, problems: i === 0 ? 2 : 1, name: NAMES[p.ecosystem], state: 'problem' })),
      ...swift,
      { ecosystem: 'npm', name: 'npm', package: 'mapgrid', version: '3.0.1', projects: [base + 'harbor-web'], state: 'ok' },
      { ecosystem: 'pypi', name: 'Python', package: 'gridmason', version: '2.2.0', projects: [], state: 'ok' },
      ...apps,
    ].filter((p) => (!c.ecosystem || p.ecosystem === c.ecosystem) && (!c.project || p.projects.includes(c.project)) && (c.state === 'all' || p.state === c.state) && p.package.includes(c.search)) };
    case 'details': {
      const state = new URLSearchParams(location.search).get('details');
      if (state) return sampleDetails(state, c);
      const app = apps.find((a) => a.package === c.package);
      if (c.ecosystem === 'swift') return swiftDetails(c);
      if (app) return { ecosystem: 'homebrew', name: 'Homebrew', package: app.package, version: app.version, page: 'https://example.com', update_to: null, reports: [], outside: true, check: app.check, uses: [{ project: '/opt/homebrew', version: app.version, first: now - 9 * D, last: now - H }] };
      const all = problems.filter((p) => p.package === c.package).map(report);
      const not_relevant = marks.filter((m) => m.ecosystem === c.ecosystem && m.package === c.package).map(({ project, advisory, reason }) => ({ project, advisory, reason }));
      return { ecosystem: c.ecosystem, name: NAMES[c.ecosystem], package: c.package, version: c.version, page: 'https://example.com', not_relevant, update_to: c.version ? (all[0]?.fixed_in ?? null) : null, reports: all, uses: [{ project: base + 'lantern-android', version: '2.14.0', first: now - 9 * D, last: now - H }, { project: base + 'ferry-api', version: '2.14.0', first: now - 9 * D, last: now - 3 * D }] };
    }
    case 'feed': return sampleFeed(c);
    case 'alerts': return { ...alerting, feeds: alerting.feeds.map((f) => ({ ...f })), total: alerting.words.length || alerting.rest_min ? sampleNews.filter((n) => n.listed).length : 0, examples: alerting.words.length || alerting.rest_min ? sampleNews.filter((n) => n.listed).slice(0, 7) : [] };
    case 'alert-words': alerting.words = c.words; return { ok: true };
    case 'advisories': return { more: false, found: problems.filter((p) => p.package.includes(c.search)).map((p, i) => ({ ...report(p), ecosystem: p.ecosystem, name: NAMES[p.ecosystem], package: p.package, affected: i ? [] : [p.version], used: true })), exploited: [{ cve: 'CVE-0000-0001', added: day(2), vendor: 'Quietfold', product: 'Print Server', name: 'Anyone who can reach the server can run programs on it', url: 'https://example.com' }] };
    case 'projects': return { projects: [...['lantern-android', 'tide-cli', 'harbor-web', 'harbor-web-cart', '/private/tmp/agent/app'].map((n) => (n[0] === '/' ? n : base + n)).map((p, i) => ({ path: p, ecosystems: [NAMES[['maven', 'cargo', 'npm', 'npm', 'npm'][i]]], packages: [318, 64, 186, 181, 12][i], last: now - [5 * H, 3 * D, 2 * H, 9 * D, 60][i], problems: problems.filter((v) => v.projects.includes(p)) })),
      { path: base + 'lantern-ios', ecosystems: ['Swift'], packages: 26, last: now - 4 * H, problems: problems.filter((v) => v.ecosystem === 'swift'), moved: moves() },
      ...many(Number(new URLSearchParams(location.search).get('projects')) || 0), ...(flag === 'deleted' ? deleted : [])].map((p) => ({ ...p, ...judged(p.path, p.problems), archived: setAside.has(p.path) || setAside.has(overview.folders!.find((f) => f.path === p.path)?.part_of ?? '') })) };
    case 'archive-project': if (c.on) setAside.add(c.path as string); else setAside.delete(c.path as string); return { ok: true };
    case 'moved-fine': fine = c.reason; overview.moved = moves(); return { ok: true };
    case 'not-relevant': {
      marks = marks.filter((m) => !(m.project === c.project && m.ecosystem === c.ecosystem && m.package === c.package && m.advisory === c.advisory));
      if (c.reason !== null) marks.push({ project: c.project, ecosystem: c.ecosystem, package: c.package, advisory: c.advisory, reason: c.reason });
      return { ok: true };
    }
    case 'live': {
      // Moves with the clock, like the real one: a download every other second or so.
      const t = Math.floor(Date.now() / 1000), pick = (v: number) => ((v * 2654435761) >>> 0) % 7;
      const seconds = Array.from({ length: 120 }, (_, i) => { const k = pick(t - 119 + i); return { checked: k < 3 ? 0 : k, waited: k === 5 ? 1 : 0, blocked: k === 6 && i % 17 === 0 ? 1 : 0, bytes: k < 3 ? 0 : k * 1_400_000 }; });
      const what = [['npm', 'pebble-colors', '4.1.0', 'ok', 'harbor-web', 'npm'], ['maven', 'io.kestrel:kestrel-compiler', '2.3.0', 'ok', 'lantern-android', 'Gradle'], ['npm', 'left-pad', '2.0.0', 'too-new', 'harbor-web', 'npm'], ['pypi', 'requests', '2.32.0', 'ok', 'tide-api', 'uv'], ['npm', 'evil-pkg', '1.0.0', 'malware', 'harbor-web', 'npm']] as const;
      const recent = Array.from({ length: 10 }, (_, k) => { const at = t - (t % 2) - 2 * k, w = what[pick(at) % what.length]; return { n: at, at, ecosystem: w[0], package: w[1], version: w[2], result: w[3], project: base + w[4], tool: w[5], bytes: w[3] === 'ok' ? 380_000 + (at % 9) * 210_000 : 0 }; });
      return { now: t, seconds, recent };
    }
    case 'statistics': return { now, step: c.days > 90 ? 'month' : 'day', series: Array.from({ length: 30 }, (_, i) => ({ at: c.days > 90 ? day(i * 30).slice(0, 7) : day(i), ecosystem: 'npm', kind: 'checked', n: i % 7 < 2 ? 12 : 200 + ((i * 97) % 260) })).concat([{ at: day(3), ecosystem: 'maven', kind: 'checked', n: 88 }, { at: day(3), ecosystem: 'npm', kind: 'waited', n: 2 }, { at: day(3), ecosystem: 'npm', kind: 'blocked', n: 1 }]),
      ecosystems: PASSING.map(([id, name], i) => ({ id, name, checked: [4120, 1860, 640, 90, 12, 0][i], bytes: [4_810_000_000, 912_000_000, 610_000_000, 74_000_000, 14_000_000, 0][i], first: [210, 96, 40, 9, 5, 0][i], held: [6, 9, 3, 1, 0, 0][i], malware: i === 1 ? 1 : 0, problems: [1, 0, 1, 1, 0, 0][i] })), projects: [{ project: base + 'lantern-android', n: 3180, bytes: 4_810_000_000 }, { project: base + 'harbor-web', n: 1860, bytes: 912_000_000 }],
      traffic: { total: 6_420_000_000, again: 2_150_000_000, since: now - 12 * D, repeated: [
        { ecosystem: 'maven', name: NAMES.maven, package: 'io.kestrel:kestrel-compiler', version: '2.3.0', file: 'kestrel-compiler-2.3.0.jar', n: 14, bytes: 812_000_000, projects: [base + 'lantern-android', base + 'tide-cli', base + 'harbor-web'] },
        { ecosystem: 'npm', name: 'npm', package: 'pebble-colors', version: '4.1.0', file: 'pebble-colors-4.1.0.tgz', n: 9, bytes: 3_400_000, projects: [base + 'harbor-web'] }] } };
    case 'history': return { now, changed_at: null, entries: [
      { id: 5, at: now - 300, actor: 'a person', action: 'relevant-again', detail: 'GHSA-xxxx-sample-5 for pebble-colors in /Users/me/Development/harbor-web' },
      { id: 4, at: now - 600, actor: 'a person', action: 'not-relevant', detail: 'GHSA-xxxx-sample-5 for pebble-colors in /Users/me/Development/harbor-web: Only used while building' },
      { id: 3, at: now - 900, actor: 'a person, with a fingerprint', action: 'allow', detail: 'npm mapgrid 3.0.1' },
      { id: 2, at: now - H, actor: 'zsh > claude > guardian', action: 'request', detail: 'cargo lattice-serde 0.9.3: Clears the advisory' },
      { id: 1, at: now - D, actor: 'the service', action: 'start', detail: 'version 0.0.1' }] };
    case 'set': if (String(c.key).startsWith('feed:')) alerting.feeds.find((f) => `feed:${f.id}` === c.key)!.on = !!c.value; else if (c.key === 'alert_list') alerting.list_min = c.value; else if (c.key === 'alert_rest') alerting.rest_min = c.value; return { ok: true };
    case 'settings': return { direct: how.directKinds(), detailed_log: false, fingerprints: null, min_age: 7, block_critical: true, block_high: false, require_https: flag !== 'plain', old_signatures: flag === 'strict' ? false : null, signed: [{ ecosystem: 'maven', name: 'Maven', on: false, text: 'Publishers sign with their own key, which has to stay the same. Most of Maven Central has it. Many Gradle plugins and some of Google’s libraries don’t.' }, { ecosystem: 'npm', name: 'npm', on: flag === 'strict', text: 'The public registry signs every version. Copies from elsewhere often lack it.' }], waits: PASSING.map(([ecosystem, name]) => ({ ecosystem, name, on: ecosystem !== 'homebrew', usual: ecosystem !== 'homebrew' })), off: false, interval: 3600, keep_deleted: 14, hold_minutes: flag === 'hold' ? 1 : 0, advisories_checked: now - 720, trusted: [{ ecosystem: 'npm', name: 'npm', pattern: '@harbor/*' }, ...['androidx.*', 'com.google.*'].map((pattern) => ({ ecosystem: 'maven', name: NAMES.maven, pattern }))], denied: [{ ecosystem: 'npm', name: 'npm', pattern: 'mapgrid-legacy' }], unsigned: flag === 'strict' ? [{ ecosystem: 'maven', name: 'Maven', pattern: 'org.lantern:*' }] : [], approvals: [{ id: 1, ecosystem: 'npm', name: 'npm', package: 'mapgrid', version: '3.0.1', expires: null, old_enough_at: now + 5 * D }, { id: 2, ecosystem: 'maven', name: NAMES.maven, package: 'org.lantern.ui:ui', version: '1.11.0', expires: null }], registries: [], version: '0.0.1' };
  }
  return { ok: true };
}
