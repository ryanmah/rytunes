<script lang="ts">
  import { Search, X } from 'lucide-svelte';
  let { value = $bindable(''), placeholder = 'Filter' }: { value?: string; placeholder?: string } = $props();
</script>

<label class="filter">
  <Search size={14} color="#8a8a92" />
  <input {placeholder} bind:value spellcheck="false" onkeydown={(e) => e.key === 'Escape' && (value = '')} />
  {#if value}<button class="clear" title="Clear" onclick={() => (value = '')}><X size={13} /></button>{/if}
</label>

<style>
  .filter { height: 34px; border-radius: 999px; background: var(--bg-input); display: flex; align-items: center; gap: 8px; padding: 0 10px 0 12px; width: 240px; max-width: 100%; }
  .filter input { flex: 1; background: none; border: 0; outline: none; font-size: 13px; min-width: 0; color: inherit; }
  .filter input::placeholder { color: var(--text-tertiary); }
  .clear { display: flex; color: var(--text-tertiary); }
  .clear:hover { color: #fff; }
</style>
