<script lang="ts">
  import { ask, explain, last, type History } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { app } from '../lib/state.svelte';
  import { moment } from '../lib/text';
  let data = $state<History | null>(last('history', { days: 365 }));
  let problem = $state('');
  $effect(() => { void app.version; void ask<History>('history', { days: 365 }).then((a) => { data = a; problem = ''; }).catch((e) => (problem = explain(e))); });
  const NAMES: Record<string, string> = {
    allow: 'Allowed', revoke: 'Approval removed', outgrown: 'Old enough, approval removed', 'used-once': 'Used the approval for one download', trust: 'Trusted', untrust: 'No longer trusted', deny: 'Never allowed', 'no-longer-deny': 'Can be used again', unsigned: 'Needs no signature', 'no-longer-unsigned': 'Needs a signature again', resume: 'Pause ended', setting: 'Setting changed',
    protection: 'Protection', containers: 'Containers', 'commit-check': 'Commit check', 'allow-secret': 'Let through in commits', 'disallow-secret': 'Stopped in commits again', 'confirm-with': 'Confirm with', request: 'An agent asked', 'not-relevant': 'Marked not relevant', 'relevant-again': 'Relevant again', 'moved-fine': 'Moved version accepted', 'moved-again': 'Moved version warned again', 'incident-opened': 'Incident opened', 'incident-closed': 'Incident closed', start: 'Service started', stop: 'Service stopped',
  };
</script>

<div class="head"><div><h1>History</h1><p class="lead">Every change to what is allowed, and who made it. Nothing here can be edited or deleted in the app.</p></div></div>
{#if data}
  {#if data.changed_at !== null}<div class="callout bad"><Icon name="stop" /><span>This history was changed from outside Guardian Shield, first at entry {data.changed_at}. Someone with admin rights did that.</span></div>{/if}
  <div class="card">
    {#each data.entries.slice(0, 300) as e (e.id)}
      <div class="row"><span class="m"><b>{NAMES[e.action] ?? e.action}</b><small>{[e.detail, `By ${e.actor}`].filter(Boolean).join('. ')}</small></span><span class="tag nowrap">{moment(e.at, data.now)}</span></div>
    {:else}<p class="empty">Nothing was changed yet.</p>{/each}
  </div>
  {#if data.entries.length > 300}<p class="key">Showing the last 300. All of them: guardian audit 365</p>{/if}
{:else if problem}<div class="card"><p class="empty">{problem}</p></div>{/if}
