<script lang="ts">
  import Feed from '../lib/Feed.svelte';
  import { go } from '../lib/state.svelte';
</script>

<div class="head">
  <div><h1>News</h1><p class="lead">What happened in the last 7 days, from the sources you turned on. Matching happens on this Mac.</p></div>
  <span class="sp"></span>
  <button class="btn" onclick={() => go('alerts', 'news')}>Alerts and feeds…</button>
</div>
<Feed />
