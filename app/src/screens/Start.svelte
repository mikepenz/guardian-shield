<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import { top } from '../lib/motion';
  import Done, { step as done } from '../lib/start/Done.svelte';
  import Extension, { step as extension } from '../lib/start/Extension.svelte';
  import Extras, { step as extras } from '../lib/start/Extras.svelte';
  import { begin, finish } from '../lib/start/first.svelte';
  import Service, { step as service } from '../lib/start/Service.svelte';
  import type { Listed } from '../lib/start/step';
  import Tools, { step as tools } from '../lib/start/Tools.svelte';
  import Welcome, { step as welcome } from '../lib/start/Welcome.svelte';
  import { app, go, inspect } from '../lib/state.svelte';

  const STEPS: Listed[] = [{ ...welcome, view: Welcome }, { ...service, view: Service }, { ...extension, view: Extension }, { ...tools, view: Tools }, { ...extras, view: Extras }, { ...done, view: Done }];
  begin();
  // What was continued past or left for later. A new window asks again, as far as the state says so.
  let passed = $state<string[]>([]);
  const s = $derived(app.setup);
  const current = $derived(s && (STEPS.find((step) => !step.done(s) && !passed.includes(step.id)) ?? STEPS[STEPS.length - 1]));
  const at = $derived(STEPS.findIndex((step) => step.id === current?.id));
  const protects = $derived(!!s && [service, extension].every((step) => step.done(s)));
  function next() {
    if (current!.id !== STEPS[STEPS.length - 1].id) return void passed.push(current!.id);
    finish();
    go('overview');
  }
</script>

<svelte:window onfocus={inspect} />

<div class="win">
  <div class="run start">
    <aside aria-label="Setup steps">
      <ol>
        {#each STEPS as step, i (step.id)}
          {@const ticked = !!s && i !== at && (step.done(s) || (i < at && !step.later))}
          <li class:done={ticked} aria-current={i === at ? 'step' : undefined} title={step.name}><i>{#if ticked}<Icon name="check" size={13} />{:else}{i + 1}{/if}</i><span>{step.name}</span>{#if ticked}<span class="vh">, done</span>{/if}</li>
        {/each}
      </ol>
      {#if s}<p class="state" class:protects role="status" title={protects ? 'Protection is on' : 'Not protected yet'}><Icon name={protects ? 'shieldok' : 'shield'} size={20} /><b>{protects ? 'Protection is on' : 'Not protected yet'}</b></p>{/if}
    </aside>
    <main class="main">
      {#if s && current}{#key current.id}<div class="body page" use:top><current.view {s} {next} later={current.later ? next : undefined} /></div>{/key}{/if}
    </main>
  </div>
</div>

<style>
  .run { grid-template-columns: 212px minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); }
  aside { display: flex; flex-direction: column; min-height: 0; padding: 44px 10px 10px; }
  ol { padding: 0 0 0 4px; }
  li span:not(.vh) { min-width: 0; }
  li i { flex: none; }
  .state { display: flex; align-items: center; gap: 10px; margin-top: auto; padding: 12px 0 4px 10px; border-top: 1px solid var(--line); color: var(--warn); }
  .state b { color: var(--text); font-weight: 500; white-space: nowrap; }
  .state.protects { color: var(--ok); }
  @container win (max-width: 820px) {
    .run { grid-template-columns: 58px minmax(0, 1fr); }
    ol { padding-left: 2px; } .run li { justify-content: center; padding: 8px 0; }
    li span:not(.vh), .state b { position: absolute; clip-path: inset(50%); width: 1px; height: 1px; overflow: hidden; }
    .state { justify-content: center; padding-left: 0; }
  }
</style>
