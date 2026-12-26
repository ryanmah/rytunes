<script lang="ts">
  // Tells the person what's missing for playing and downloading (yt-dlp, a JS runtime).
  import { TriangleAlert } from 'lucide-svelte';
  import { api, type YtStatus } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let status = $state<YtStatus | null>(null);
  $effect(() => { app.route; api.ytStatus().then((s) => (status = s)).catch(() => {}); });
  const os = navigator.userAgent.includes('Windows') ? 'win' : navigator.userAgent.includes('Mac') ? 'mac' : 'linux';
  const ytdlpCmd = { win: 'winget install yt-dlp.yt-dlp', mac: 'brew install yt-dlp', linux: 'pipx install yt-dlp' }[os];
  const denoCmd = { win: 'winget install DenoLand.Deno', mac: 'brew install deno', linux: 'curl -fsSL https://deno.land/install.sh | sh' }[os];
</script>

{#if status && (!status.ytdlp || !status.jsRuntime)}
  <div class="banner">
    <TriangleAlert size={18} />
    <div>
      {#if !status.ytdlp}
        <b>Install yt-dlp to play and download.</b> Searching works without it. In a terminal, run <code>{ytdlpCmd}</code>{#if !status.jsRuntime} and <code>{denoCmd}</code>{/if}, then restart ryTunes, or point to yt-dlp in
      {:else}
        <b>YouTube may refuse downloads (HTTP 403)</b> because no JavaScript runtime was found for yt-dlp. Install Deno with <code>{denoCmd}</code> and restart ryTunes. More options in
      {/if}
      <button onclick={() => app.navigate({ page: 'settings', section: 'youtube' })}>Settings → YouTube Music</button>.
    </div>
    <button class="setup" onclick={() => (app.setupOpen = true)}>Set up…</button>
  </div>
{/if}

<style>
  .banner {
    display: flex; gap: 12px; align-items: flex-start; padding: 12px 16px; border-radius: 10px; margin-bottom: 22px;
    background: rgba(255, 59, 78, 0.1); border: 1px solid rgba(255, 59, 78, 0.28); font-size: 13px; line-height: 1.5; color: #e8e8ec;
  }
  .banner :global(svg) { color: var(--accent-badge-text); flex-shrink: 0; margin-top: 1px; }
  code { background: rgba(255, 255, 255, 0.08); padding: 1px 6px; border-radius: 4px; font-size: 12px; user-select: text; }
  button { text-decoration: underline; font-weight: 600; }
  .banner > div { flex: 1; }
  .setup { text-decoration: none; flex-shrink: 0; align-self: center; background: #fff; color: #000; border-radius: 999px; padding: 6px 14px; font-size: 12.5px; font-weight: 700; }
</style>
