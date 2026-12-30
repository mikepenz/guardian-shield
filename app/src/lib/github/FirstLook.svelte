<script lang="ts">
  // Before the first look GitHub is not asked. This says what a look does.
  import Icon from '../Icon.svelte';
  let { look }: { look: () => void } = $props();
</script>

<div class="head"><div><h1>Your GitHub repositories</h1><p class="lead">Some of GitHub’s defaults let a stranger’s code run with your rights. See which of your repositories are open to that.</p></div></div>
<div class="card first">
  <p>Asked with your own <code>gh</code> sign-in: which repositories you own, and for those you pick their settings for Actions, branches, releases, secrets, dependencies and access, and their workflow files.</p>
  <ul>
    <li><Icon name="check" size={16} /><span>Read only. Nothing on GitHub is changed. You get the page or a command to change it yourself.</span></li>
    <li><Icon name="check" size={16} /><span>What is found is kept until you quit Guardian Shield. The names of your repositories and your picks are remembered. A finding that you send to Claude is written to a temporary file.</span></li>
    <li><Icon name="check" size={16} /><span>The background service and agents don’t get the results.</span></li>
    <li><Icon name="check" size={16} /><span>Workflows are checked more thoroughly if <code>zizmor</code> is installed. It runs on this Mac, without your sign-in.</span></li>
  </ul>
  <button class="btn primary" onclick={look}><Icon name="search" size={15} />List my repositories</button>
</div>

<style>
  .first { display: grid; justify-items: start; gap: 16px; max-width: 620px; padding: 22px; }
  p { text-wrap: pretty; }
  ul { display: grid; gap: 8px; list-style: none; color: var(--text-2); }
  li { display: flex; gap: 10px; }
  li :global(.ico) { margin-top: 2px; color: var(--text-3); }
</style>
