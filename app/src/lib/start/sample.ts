// Invented first-run states for the preview build. ?start=welcome|service|extension|tools|extras|done opens a step.
// &fail=cancel|trust|approve|restart|denied|error|tools|command makes it fail there. &gradle=none, &tools=conflict
// and &state=no-agents change what is found. The preview presses the buttons that lead there.
import * as how from '../mode/sample';

const q = new URLSearchParams(location.search), at = q.get('start'), fail = q.get('fail');
const n = ['welcome', 'service', 'extension', 'tools', 'extras', 'done'].indexOf(at ?? '');
const mac = { installed: n > 1 || fail === 'trust', trusted: n > 1, extension: n > 2 ? 'on' : 'missing', connected: n > 3, command: false, container: false, login: false };
let skill = 'missing', trusted: { ecosystem: string; name: string; pattern: string }[] = [], asked = false;
if (at) localStorage.setItem('first-run', 'open');
else localStorage.removeItem('first-run');

const MAIN = '.start [data-go]';
const presses = at ? [
  ...(at === 'service' || (at === 'extension' && !mac.installed) ? [MAIN] : []),
  ...(at === 'done' ? [MAIN] : []),
  ...(fail === 'command' ? ['[aria-label="The guardian command"]'] : fail === 'tools' ? [MAIN, '.sheet .btn.primary'] : fail ? [MAIN] : []),
] : [];
function press() {
  const next = presses.shift();
  if (next) setTimeout(() => { document.querySelector<HTMLElement>(next)?.click(); press(); }, 250);
}
press();

const tool = (name: string, file: string, line: string) => ({ name, file: `/Users/me/${file}`, lines: [line],
  state: q.get('tools') === 'conflict' && name === 'Gradle' ? 'conflict' : mac.connected ? 'ready' : 'change',
  why: q.get('tools') === 'conflict' && name === 'Gradle' ? 'gradle.properties already names a trust store of its own. Remove that line, or keep it and add our certificate to it.' : '' });
const tools = () => [
  ...(q.get('gradle') === 'none' ? [] : [tool('Gradle', '.gradle/gradle.properties', 'systemProp.javax.net.ssl.trustStore=/Library/GuardianShield/java-trust.jks')]),
  tool('Node and containers', '.zshenv', 'export NODE_EXTRA_CA_CERTS=/Library/GuardianShield/ca.pem'),
  tool('uv', '.config/uv/uv.toml', 'system-certs = true'),
];

/** Undefined for what the rest of the sample data answers. */
export function start(name: string, args: Record<string, any>): unknown {
  if (!at) return;
  const c = args.command;
  switch (name) {
    case 'setup_state': return { service: mac.installed, installed: mac.installed, trusted: mac.trusted || how.served(), ...how.setup(), extension: mac.extension, extension_old: false, command: mac.command, container: mac.container, login: mac.login, fingerprint: true, tools: mac.installed ? [...tools(), ...how.serverTools(mac.connected ? 'ready' : 'change')] : [] };
    case 'install_service':
      if (fail === 'cancel') throw 'cancelled';
      mac.installed = true;
      // For the person who is about to choose the server on this Mac, where nothing is trusted.
      if (args.trust === false) return null;
      if (fail === 'trust') throw '/usr/bin/security failed: The authorization was canceled by the user.';
      mac.trusted = true;
      return null;
    case 'setup_apply': if (fail === 'tools') throw 'Permission denied (os error 13)'; mac.connected = true; return null;
    case 'install_command': if (fail === 'command') throw 'cancelled'; mac.command = true; return null;
    case 'remove_command': mac.command = false; return null;
    case 'install_container': mac.container = true; return null;
    case 'remove_container': mac.container = false; return null;
    case 'login': return (mac.login = args.on);
    case 'import_state': return { folders: [], usual: ['/Users/me/Development', '/Users/me/Projects'], at: null, projects: 0, packages: 0, running: false };
    case 'skill_state': return q.get('state') === 'no-agents' ? [] : [{ agent: 'Claude Code', file: '/Users/me/.claude/skills/guardian-shield/SKILL.md', state: skill }];
    case 'skill_install': skill = 'ready'; return null;
    case 'skill_remove': skill = 'missing'; return null;
    case 'ask': break;
    default: return;
  }
  if (c.command === 'overview' && !mac.installed) throw 'not-running';
  if (c.command === 'settings') return { min_age: 7, trusted };
  if (c.command === 'trust') { trusted = [...trusted, { ecosystem: c.ecosystem, name: 'Gradle', pattern: c.pattern }]; return { ok: true }; }
  if (c.command === 'untrust') { trusted = trusted.filter((t) => t.pattern !== c.pattern); return { ok: true }; }
  if (c.command === 'protection' && c.on) {
    // Allowed by the second try, as after a visit to System Settings.
    if (fail === 'approve' && !asked) { asked = true; throw 'needs-approval'; }
    if (fail === 'restart') throw 'needs-restart';
    if (fail === 'denied') throw 'permission denied';
    if (fail === 'error') throw 'the network extension did not answer';
    mac.extension = 'on';
    return { ok: true };
  }
}
