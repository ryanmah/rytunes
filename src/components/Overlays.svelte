<script lang="ts">
  // Name prompt (new / rename playlist) and the toast line.
  import { app } from '../lib/app.svelte';
  let value = $state('');
  let input = $state<HTMLInputElement>();
  $effect(() => {
    if (app.prompt) { value = app.prompt.value; queueMicrotask(() => { input?.focus(); input?.select(); }); }
  });
  function close(v: string | null) {
    const p = app.prompt;
    app.prompt = null;
    p?.resolve(v && v.trim() ? v.trim() : null);
  }
</script>

{#if app.prompt}
  <div class="scrim" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close(null)}>
    <form class="dialog" onsubmit={(e) => { e.preventDefault(); close(value); }}>
      <h2>{app.prompt.title}</h2>
      <input bind:this={input} bind:value onkeydown={(e) => e.key === 'Escape' && close(null)} placeholder="Name" />
      <div class="buttons">
        <button type="button" class="pill" onclick={() => close(null)}>Cancel</button>
        <button type="submit" class="pill selected" disabled={!value.trim()}>{app.prompt.ok}</button>
      </div>
    </form>
  </div>
{/if}

{#if app.toast}
  <div class="toast">{app.toast}</div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.62); z-index: 200; display: flex; align-items: center; justify-content: center; }
  .dialog { width: 400px; background: var(--bg-popover); backdrop-filter: var(--blur); -webkit-backdrop-filter: var(--blur); border: 1px solid var(--border-strong); border-radius: 14px; padding: 24px; }
  h2 { margin: 0 0 16px; font-size: 20px; font-weight: 700; }
  input {
    width: 100%; height: 40px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-strong);
    padding: 0 12px; outline: none; font-size: 14px;
  }
  input:focus { border-color: #4a4a52; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 20px; }
  .toast {
    position: fixed; bottom: 108px; left: 50%; transform: translateX(-50%); z-index: 150; background: #fff; color: #000;
    padding: 10px 18px; border-radius: 999px; font-size: 13px; font-weight: 600; box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
  }
</style>
