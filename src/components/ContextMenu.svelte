<script lang="ts">
  import { ChevronRight } from 'lucide-svelte';
  import { app, type MenuItem } from '../lib/app.svelte';

  let el = $state<HTMLDivElement>();
  let pos = $state({ x: 0, y: 0 });
  let openSub = $state<number | null>(null);
  let flip = $state(false);

  // Keep the menu on screen.
  $effect(() => {
    const m = app.menu;
    if (!m || !el) return;
    openSub = null;
    const r = el.getBoundingClientRect();
    const x = Math.min(m.x, innerWidth - r.width - 8);
    pos = { x, y: Math.min(m.y, innerHeight - r.height - 8) };
    // Open submenus to the left when there's no room on the right.
    flip = x + r.width * 2 + 16 > innerWidth;
  });

  function run(it: MenuItem) {
    if ('separator' in it || it.disabled) return;
    if (it.submenu) return;
    app.menu = null;
    it.action?.();
  }
</script>

<svelte:window onmousedown={(e) => { if (app.menu && !el?.contains(e.target as Node)) app.menu = null; }}
               onkeydown={(e) => e.key === 'Escape' && (app.menu = null)} onblur={() => (app.menu = null)} />

{#snippet list(items: MenuItem[], sub: boolean)}
  {#each items as it, i}
    {#if 'separator' in it}
      <div class="sep"></div>
    {:else}
      <div class="item-wrap" role="none" onmouseenter={() => !sub && (openSub = it.submenu ? i : null)}>
        <button class="item" class:danger={it.danger} class:open={!sub && openSub === i} disabled={it.disabled}
                onclick={() => (it.submenu ? (openSub = i) : run(it))}>
          <span>{it.label}</span>
          {#if it.submenu}<ChevronRight size={14} />{/if}
        </button>
        {#if it.submenu && openSub === i}
          <div class="menu sub" class:flip>{@render list(it.submenu, true)}</div>
        {/if}
      </div>
    {/if}
  {/each}
{/snippet}

{#if app.menu}
  <div class="menu" bind:this={el} style:left="{pos.x}px" style:top="{pos.y}px" role="menu" tabindex="-1"
       oncontextmenu={(e) => e.preventDefault()}>
    {@render list(app.menu.items, false)}
  </div>
{/if}

<style>
  .menu {
    position: fixed; z-index: 100; min-width: 210px; padding: 6px;
    background: var(--bg-popover); backdrop-filter: var(--blur); -webkit-backdrop-filter: var(--blur); border: 1px solid var(--border-strong); border-radius: 10px;
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.6);
  }
  .menu.sub { position: absolute; left: 100%; top: -6px; margin-left: 4px; max-height: 60vh; overflow-y: auto; }
  .menu.sub.flip { left: auto; right: 100%; margin: 0 4px 0 0; }
  .item.open { background: var(--bg-control-active); color: #fff; }
  .item-wrap { position: relative; }
  .item {
    display: flex; justify-content: space-between; align-items: center; width: 100%; padding: 8px 10px;
    border-radius: 6px; font-size: 13px; text-align: left; color: #e8e8ec; gap: 16px; white-space: nowrap;
  }
  .item:hover:not(:disabled) { background: var(--bg-control-active); color: #fff; }
  .item.danger { color: var(--accent-badge-text); }
  .sep { height: 1px; background: var(--border-strong); margin: 5px 4px; }
</style>
