<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import { leave, removal, type Left } from '../lib/uninstall/uninstall.svelte';

  const LEFT: Record<Left, [string, string]> = {
    certificate: ['The certificate is still trusted', 'It can’t do harm, since its key was deleted. To remove it, open Keychain Access, search for “Guardian Shield” and delete it.'],
    extension: ['macOS still lists the network extension', 'It no longer runs. It goes away with the app, at the latest when you restart your Mac.'],
    login: ['The app is still listed under Login Items', 'You can remove it in System Settings, under General, Login Items & Extensions.'],
    skill: ['The skill for coding agents is still there', 'Delete the folder “guardian-shield” in the skills folder of your agent.'],
  };
  const done = $derived(removal.step === 'done');
  let title: HTMLHeadingElement | undefined = $state();
  $effect(() => { if (done) title?.focus(); });
</script>

<div class="win"><main class="main gone">
  <div class="page">
    <div class="head"><div><h1 tabindex="-1" bind:this={title}>{done ? 'Guardian Shield is removed.' : 'Removing Guardian Shield…'}</h1>
    <p class="lead" role="status">{done ? 'Your tools reach the package registries directly again. Open a new terminal, so they no longer look for our certificate.' : 'macOS asks for the password of an administrator, and maybe once more for the certificate and the network extension.'}</p></div></div>
    {#if done}
      {#if removal.left.length}
        <section class="sec">
          <header><h3>Left for you</h3></header>
          <div class="card">{#each removal.left as id (id)}<div class="row"><Icon name="warn" tone="held" /><span class="m"><b>{LEFT[id][0]}</b><small>{LEFT[id][1]}</small></span></div>{/each}</div>
        </section>
      {/if}
      <div class="acts sec"><button class="btn primary" onclick={leave}>Move the app to the Trash and quit</button></div>
    {/if}
  </div>
</main></div>

<style>
  .gone { margin-left: 8px; }
  .page { max-width: 680px; padding-top: 72px; }
  h1:focus { outline: none; }
</style>
