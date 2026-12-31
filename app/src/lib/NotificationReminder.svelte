<script lang="ts">
  import Icon from './Icon.svelte';
  import { action, allow, dismiss, reminder, type Permission } from './notifications.svelte';

  const SAYS: Record<Exclude<Permission, 'allowed'>, [string, string]> = {
    ask: ['Guardian Shield can’t notify you yet.', 'It would tell you about malware, and about downloads that wait for your answer.'],
    denied: ['Notifications are turned off.', 'You won’t hear about malware, or about downloads that wait for your answer.'],
    silent: ['Notifications show no banner.', 'Choose Banners or Alerts for Guardian Shield, or you may miss malware and downloads that wait for your answer.'],
  };
  const now = $derived(reminder());
</script>

{#if now}
  <div class="callout held">
    <Icon name="warn" />
    <span class="m"><b>{SAYS[now][0]}</b> {SAYS[now][1]}</span>
    <button class="btn sm primary" onclick={allow}>{action(now)}</button>
    <button class="btn sm ghost" onclick={dismiss}>Don’t remind me</button>
  </div>
{/if}

<style>
  .callout { flex-wrap: wrap; align-items: center; }
  .m { flex: 1 1 260px; min-width: 0; }
</style>
