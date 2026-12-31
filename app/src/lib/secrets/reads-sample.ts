import type { Watched } from '../api';

const now = Math.floor(Date.now() / 1000);
export const reads: Watched = {
  now, on: true, available: true, state: 'running', detail: '',
  model: { on: true, has_key: true, name: 'perplexity/guardian-1-decider', problem: null, threshold: 0.7 },
  accesses: [
    { id: '1', program: '/opt/homebrew/bin/node', signer: 'ABCDE12345', parents: '/bin/sh < /opt/homebrew/bin/node < /bin/zsh', kind: 'AWS', file: '~/.aws/credentials', wrote: false, level: 2, why: 'opened from inside an installed package, as an install script would', score: null, first: now - 400, last: now - 400, count: 1, who: '', refused: 'it does what it is told, so approving it would approve whoever uses it', proof: 1 },
    { id: '2', program: '~/.local/share/tool/bin/helper', signer: '', parents: '/bin/zsh', kind: 'SSH', file: '~/.ssh/id_ed25519', wrote: false, level: 2, why: 'the model finds it likely to be theft', score: 0.86, first: now - 7200, last: now - 3600, count: 3, who: 'file:3f9a', proof: 0 },
    { id: '3', program: '/bin/cat', signer: 'Apple', parents: '/bin/zsh < /Applications/Ghostty.app/Contents/MacOS/ghostty', kind: 'netrc', file: '~/.netrc', wrote: false, level: 1, why: 'not a program that is known to use this file', score: 0.12, first: now - 9000, last: now - 9000, count: 1, who: '', refused: 'it is part of macOS, which anything can run', proof: 2 },
  ],
  accepted: [{ who: 'team:2BUA8C4S2C:com.1password.op', program: '/opt/homebrew/bin/op', file: '~/.config/op/config', wrote: false, at: now - 86400 },
    { who: 'file:77c1', program: '~/Development/tide-cli/target/release/bench', file: '', wrote: false, at: now - 3600 }],
};
