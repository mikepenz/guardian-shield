<script module lang="ts">
  import type { Step } from './step';
  export const step: Step = { id: 'extras', name: 'Extras', done: () => false };
</script>

<script lang="ts">
  import Command from './extras/Command.svelte';
  import Google from './extras/Google.svelte';
  import Login from './extras/Login.svelte';
  import Skill from './extras/Skill.svelte';
  import Page from './Page.svelte';
  import type { Props } from './step';

  let { s, next }: Props = $props();
</script>

<Page title="A few extras" lead="All optional, and off until you turn them on. You can change each one later.">
  <!-- Each decides for itself whether it is offered. -->
  <div class="card"><Google {s} /><Skill /><Command {s} /><Login {s} /></div>
  {#snippet actions()}<button class="btn primary" data-go onclick={next}>Continue</button>{/snippet}
</Page>

<style>
  .card { margin-top: 22px; }
</style>
