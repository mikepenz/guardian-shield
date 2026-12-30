import type { Finding } from '../api';
import type { Guide } from './guides';

/** What Claude is asked to do about one finding of this Mac. */
export function prompt(f: Finding, guide?: Guide): string {
  return [
    'Guardian Shield checked how this Mac is set up. Help me fix this finding.',
    `Finding: ${f.title} (${f.state === 'bad' ? 'not safe' : 'could be safer'})\n${f.text}`,
    `Why it matters: ${f.why}`,
    `What to do: ${f.fix}`,
    guide && `Steps:\n${guide.steps.map((s, i) => `${i + 1}. ${s.text}${s.code ? `\n   ${s.code}` : ''}`).join('\n')}`,
    guide?.note,
    'Show me what you will change before you change it. Give me commands that need sudo to run myself. Do not print passwords or tokens that a file holds. Check again with `guardian check`.',
  ].filter(Boolean).join('\n\n');
}
