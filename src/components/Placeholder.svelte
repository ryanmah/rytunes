<script lang="ts">
  import { app } from '../lib/app.svelte';
  let { name }: { name: string } = $props();
  $effect(() => { app.resetTint(); });
</script>

<div class="page">
  <div class="overline">Coming next</div>
  <h1>{name}</h1>
  <p>This screen isn't in the Rust prototype yet. Albums, album pages, playback and the play queue work today.</p>
  <button class="pill" onclick={() => app.navigate({ page: 'albums' })}>Go to Albums</button>
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; }
  h1 { font-size: 44px; font-weight: 800; letter-spacing: -1.2px; margin: 8px 0 14px; }
  p { color: var(--text-secondary); max-width: 520px; line-height: 1.55; margin: 0 0 20px; }
</style>
