<script lang="ts">
  let { text, json = false }: { text: string; json?: boolean } = $props();
  /** Splits into pieces with a tone. Joined, they are the text again. */
  const parts = $derived(json
    ? [...text.matchAll(/("(?:[^"\\]|\\.)*")(?=(\s*:)?)|[^"]+/g)].map((m) => [m[0], m[1] ? (m[2] ? 'k' : 's') : 'p'])
    : text.split(/(\s+)/).map((w, i) => [w, i === 0 ? 'k' : /^-/.test(w) ? 'p' : w.startsWith('/') ? 's' : '']));
</script>

<code class="code">{#each parts as [word, tone]}<span class={tone}>{word}</span>{/each}</code>
