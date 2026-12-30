<script lang="ts">
  import Code from '../lib/Code.svelte';
  import { call } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Seg from '../lib/Seg.svelte';
  import { rememberTerminal, terminal } from '../lib/terminal';
  import { copy, fail, toast } from '../lib/state.svelte';
  import { home } from '../lib/text';

  interface Place { agent: string; file: string; state: 'ready' | 'old' | 'missing' }
  let skill = $state<Place[]>([]), loaded = $state(false);
  const load = () => call<Place[]>('skill_state').then((s) => { skill = s; loaded = true; }).catch((e) => fail(e));
  void load();
  const missing = $derived(skill.some((s) => s.state === 'missing')), todo = $derived(skill.some((s) => s.state !== 'ready'));
  async function change(command: 'skill_install' | 'skill_remove', done: string) {
    try { await call(command); toast(done); } catch (e) { fail(e); }
    await load();
  }
  const NAMES: Record<string, string> = { rex: 'Rex' };
  let terminals = $state<string[]>([]), chosen = $state(terminal() ?? '');
  call<string[]>('claude_terminals').then((t) => (terminals = t)).catch((e) => fail(e));
  function open(id: string) { chosen = id; rememberTerminal(id || null); }
  const command = 'claude mcp add guardian -- /Library/GuardianShield/bin/guardian mcp';
  const config = JSON.stringify({ mcpServers: { guardian: { command: '/Library/GuardianShield/bin/guardian', args: ['mcp'] } } }, null, 2);
</script>

<div class="head"><div><h1>Agents</h1><p class="lead">Let coding agents find and fix problems. They can ask for approval, but only you can give it.</p></div></div>
<div class="cols">
  <div>
    {#if skill.length}
      <section class="sec">
        <header><h3>Skill for your agents</h3><span>For all projects</span></header>
        <div class="card">
          <div class="row"><span class="m"><b>{todo ? 'Teach your agents to work with Guardian Shield' : 'Your agents know Guardian Shield'}</b><small>What to do when a download is refused, how to fix known problems, and not to work around a block.</small></span>
            {#if todo}<button class="btn sm primary" onclick={() => change('skill_install', 'Your agents know it from their next session on')}>{missing ? 'Install' : 'Update'}</button>{:else}<button class="btn sm" onclick={() => change('skill_remove', 'The skill was removed')}>Remove</button>{/if}</div>
          {#each skill as s (s.agent)}<div class="row"><span class="m"><b>{s.agent}</b><small>{home(s.file)}</small></span><span class="tag">{s.state === 'ready' ? 'Installed' : s.state === 'old' ? 'Another version' : 'Not installed'}</span></div>{/each}
        </div>
      </section>
    {:else if loaded}<p class="lead" style="margin-bottom:28px">No coding agent was found on this Mac. Once you install one, you can teach it here to work with Guardian Shield.</p>{/if}
    {#if terminals.length}
      <section class="sec">
        <header><h3>Send to Claude</h3><span>From a finding or a package</span></header>
        <div class="card">
          <div class="row"><span class="m"><b>Where it opens</b><small>Automatic is the terminal that Claude Code was last used in.</small></span>
            <Seg label="Where Send to Claude opens" value={chosen} options={[['', 'Automatic'], ...terminals.map((id) => [id, NAMES[id] ?? id] as const)]} pick={open} /></div>
        </div>
      </section>
    {/if}
    <section class="sec">
      <header><h3>Claude Code</h3><span>Direct access over MCP</span></header>
      <div class="card pad"><Code text={command} /><div class="acts" style="margin-top:12px"><button class="btn sm" onclick={() => copy(command, 'Command')}><Icon name="copy" size={14} />Copy command</button></div></div>
    </section>
    <section class="sec">
      <header><h3>Other agents</h3><span>Any that speak MCP</span></header>
      <div class="card pad"><Code text={config} json /><div class="acts" style="margin-top:12px"><button class="btn sm" onclick={() => copy(config, 'Settings')}><Icon name="copy" size={14} />Copy settings</button></div></div>
    </section>
  </div>
  <div>
    <section class="sec"><header><h3>Agents can</h3></header>
      {#each ['List known problems by project', 'Explain why a download was refused', 'See what is new', 'Ask you for an approval'] as t}<div class="mini"><Icon name="check" size={15} /><b>{t}</b></div>{/each}
    </section>
    <section class="sec"><header><h3>Agents can’t</h3></header>
      {#each ['Approve or trust packages', 'Pause or turn off protection', 'Change settings'] as t}<div class="mini"><Icon name="close" size={15} /><b>{t}</b></div>{/each}
    </section>
  </div>
</div>
