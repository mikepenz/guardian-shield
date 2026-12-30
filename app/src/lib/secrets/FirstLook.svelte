<script lang="ts">
  // Before the first look nothing is read. This says what a look does.
  import Icon from '../Icon.svelte';
  let { look }: { look: () => void } = $props();
</script>

<div class="head"><div><h1>Secrets in plain text</h1><p class="lead">A password or token in a file can be read by any program you start, agents included.</p></div></div>
<div class="card first">
  <p>Looked at are the settings of package tools, Git, clouds, databases and AI tools, your shell profiles and command histories, and your SSH keys. Also the <code>.env</code> and settings files of the projects Guardian Shield knows.</p>
  <ul>
    <li><Icon name="check" size={16} /><span>Only where a secret is and what kind it is are kept, until you quit Guardian Shield. Never the secret itself.</span></li>
    <li><Icon name="check" size={16} /><span>Nothing is sent and nothing is changed.</span></li>
    <li><Icon name="check" size={16} /><span>Agents can’t ask for this list.</span></li>
  </ul>
  <button class="btn primary" onclick={look}><Icon name="search" size={15} />Look for secrets</button>
</div>

<style>
  .first { display: grid; justify-items: start; gap: 16px; max-width: 620px; padding: 22px; }
  p { text-wrap: pretty; }
  ul { display: grid; gap: 8px; list-style: none; color: var(--text-2); }
  li { display: flex; gap: 10px; }
  li :global(.ico) { margin-top: 2px; color: var(--text-3); }
</style>
