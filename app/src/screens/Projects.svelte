<script lang="ts">
  import { ask, type Project } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { app, copy, go } from '../lib/state.svelte';
  import { folder, home, plural, tone } from '../lib/text';

  let projects = $state<Project[] | null>(null);
  $effect(() => {
    void app.version;
    void ask<{ projects: Project[] }>('projects').then((a) => (projects = a.projects)).catch(() => {});
  });
  const current = $derived(projects?.find((p) => p.path === app.chosen) ?? projects?.[0]);
  const prompt = (p: Project) => `Fix the known problems in the packages of ${p.path}. Guardian Shield found:\n${p.problems.map((v) => `- ${v.package} ${v.version} (${v.ecosystem}, ${v.advisory}, ${v.severity}): ${v.fixed_in ? `fixed in ${v.fixed_in}` : 'no fixed version yet'}`).join('\n')}\nUpdate to a fixed version, run the tests, and check again with the list_vulnerabilities tool of Guardian Shield. If a version is refused because it is too new, use the oldest one that has the fix.`;
</script>

<div class="head"><div><h1>Projects</h1><p class="lead">Which project uses what, and what to fix first.</p></div></div>
{#if projects && current}
  <div class="split">
    <div class="card" role="listbox" aria-label="Projects">
      {#each projects as p (p.path)}
        <button class="row" role="option" aria-selected={p === current} onclick={() => (app.chosen = p.path)}>
          <span class="m"><b>{folder(p.path)}</b><small>{p.ecosystems.join(', ')}, {plural(p.packages, 'package')}</small></span>
          {#if p.problems.length}<span class="st {p.problems.some((v) => v.malware) ? 'bad' : 'held'}">{p.problems.length} to fix</span>{/if}
        </button>
      {/each}
    </div>
    <div>
      <h2>{folder(current.path)}</h2>
      <p class="lead">{home(current.path)}</p>
      <div class="acts" style="margin:14px 0 22px"><button class="btn sm" onclick={() => go('packages', '', 'all', 'all', current.path)}><Icon name="packages" size={14} />{plural(current.packages, 'package')}</button></div>
      {#if current.problems.length}
        <section class="sec">
          <header><h3>Known problems</h3></header>
          <div class="card">
            {#each current.problems as v}
              <button class="row" onclick={() => (app.details = { ecosystem: v.ecosystem, package: v.package, version: v.version })}><span class="m"><b>{v.package} <span class="tag">{v.version}</span></b><small>{v.fixed_in ? `Update to ${v.fixed_in}` : 'No fixed version yet'}, {v.advisory}</small></span><span class="st {tone(v)}">{v.malware ? 'Malware' : v.severity === 'Unknown' ? 'Not rated' : v.severity}</span></button>
            {/each}
          </div>
        </section>
        <button class="btn primary" onclick={() => copy(prompt(current), 'Prompt')}><Icon name="copy" size={15} />Copy prompt for an agent</button>
      {:else}<p>Nothing to fix.</p>{/if}
    </div>
  </div>
{:else if projects}
  <div class="card"><p class="empty">Projects show up here after their first download.</p></div>
{/if}
