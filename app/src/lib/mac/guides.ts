// How a person carries out a fix by hand. A finding with no guide of its own only offers its text to copy.
export interface Step { text: string; code?: string; what?: 'command' | 'line' }
export interface Guide { steps: Step[]; note?: string }

/** The settings of sudo are only edited with the command that checks them: a mistake can lock everyone out. */
const sudoers: Guide = {
  steps: [
    { text: 'A mistake in these settings can lock you out of administrator rights. Open them in Terminal with this command, which checks them before it saves.', code: 'sudo visudo', what: 'command' },
    { text: 'The editor is vi. Press i to type. When done, press Esc, type :wq and press Return. To leave without changes, press Esc, type :q! and press Return.' },
    { text: 'If it reports a mistake, press e to correct it, or x to leave everything as it was. Never press Q.' },
  ],
  note: 'The rule may be in a file in /private/etc/sudoers.d instead. Open that one with sudo visudo -f followed by its path. If this is new to you, ask someone who knows it first.',
};

const touchId: Guide = {
  steps: [
    { text: 'Open the file in Terminal. It may be new and empty.', code: 'sudo nano /etc/pam.d/sudo_local', what: 'command' },
    { text: 'Add this line exactly, on a line of its own. A wrong line here can stop sudo from working.', code: 'auth       sufficient     pam_tid.so', what: 'line' },
    { text: 'Press Control-O, then Return to save, and Control-X to leave.' },
  ],
};

export const GUIDES: Record<string, Guide> = { 'sudo-password': sudoers, 'sudo-time': sudoers, 'sudo-terminal': sudoers, 'sudo-touch-id': touchId };
