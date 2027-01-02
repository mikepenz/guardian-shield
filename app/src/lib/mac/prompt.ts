import type { Finding } from '../api';
import type { Guide } from './guides';

/** The task for Claude about one finding of this Mac, as markdown. */
export function prompt(f: Finding, guide?: Guide): string {
  return [
    '# Fix a finding about this Mac',
    'Guardian Shield checked how this Mac is set up. Help me fix this finding.',
    `## ${f.title} (${f.state === 'bad' ? 'not safe' : 'could be safer'})\n\n${f.text}`,
    `## Why it matters\n\n${f.why}`,
    `## What to do\n\n${f.fix}${f.caveat ? `\n\n${f.caveat}` : ''}`,
    guide && `## Steps\n\n${guide.steps.map((s, i) => `${i + 1}. ${s.text}${s.code ? `\n\n   \`\`\`\n   ${s.code}\n   \`\`\`` : ''}`).join('\n')}`,
    guide?.note,
    '## Rules\n\n- Show me what you will change before you change it.\n- Give me commands that need sudo to run myself.\n- Do not print passwords or tokens that a file holds.\n- Check again with `guardian check`.',
  ].filter(Boolean).join('\n\n') + '\n';
}
