<script lang="ts">
  import Code from '../lib/Code.svelte';
  import Icon from '../lib/Icon.svelte';
  import { copy } from '../lib/state.svelte';
  const command = 'claude mcp add guardian -- /Library/GuardianShield/bin/guardian mcp';
  const config = JSON.stringify({ mcpServers: { guardian: { command: '/Library/GuardianShield/bin/guardian', args: ['mcp'] } } }, null, 2);
</script>

<div class="head"><div><h1>Agents</h1><p class="lead">Let coding agents find and fix problems. They can ask for approval, but only you can give it.</p></div></div>
<div class="cols">
  <div>
    <section class="sec">
      <header><h3>Claude Code</h3></header>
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
