// Where “Send to Claude” opens. Only the choice is remembered. Where storage is refused, Claude Code chooses.
export const terminal = () => { try { return localStorage.getItem('claude-terminal'); } catch { return null; } };
export const rememberTerminal = (id: string | null) => { try { if (id) localStorage.setItem('claude-terminal', id); else localStorage.removeItem('claude-terminal'); } catch {} };
