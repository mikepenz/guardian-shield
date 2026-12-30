<script lang="ts">
  import { explain, type GitHubRepository } from '../api';
  import Icon from '../Icon.svelte';
  import Finding from './Finding.svelte';
  import { count, groups } from './list';
  import { audit, failed, report, session } from './session.svelte';

  let { repo }: { repo: GitHubRepository } = $props();
  const found = $derived(report(repo.name)), error = $derived(failed(repo.name));
  const sum = $derived.by(() => {
    if (!found) return '';
    const bad = count(found, 'bad'), weak = count(found, 'weak'), unknown = count(found, 'unknown');
    const parts = [bad && `${bad} not safe`, weak && `${weak} could be safer`, `${count(found, 'good')} good`, unknown && `${unknown} not checked`];
    return parts.filter(Boolean).join(' · ');
  });
</script>

<div class="title">
  <div>
    <h2>{repo.name}</h2>
    <p class="about">{[repo.private ? 'Private' : 'Public', repo.fork && 'fork', repo.archived && 'archived', sum].filter(Boolean).join(' · ')}</p>
  </div>
  <button class="btn sm" disabled={session.running} onclick={() => audit([repo.name])}>{found || error ? 'Check again' : 'Check this one'}</button>
</div>
{#if error}<div class="callout held"><Icon name="warn" /><span>{explain(error)}</span></div>{/if}
{#if found}
  {#each groups(found) as g (g.title)}
    <section class="sec">
      <header><h3>{g.title}</h3></header>
      <div class="card list-of">{#each g.of as f (f.id)}<Finding finding={f} repository={repo.name} />{/each}</div>
    </section>
  {/each}
{:else if !error}
  <div class="card"><p class="empty">Not checked yet.</p></div>
{/if}

<style>
  .title { margin-bottom: 18px; }
  .about { margin-top: 3px; color: var(--text-3); font-size: 12.5px; }
  .list-of > :global(* + *) { border-top: 1px solid var(--line); }
  .sec { margin-bottom: 20px; }
</style>
