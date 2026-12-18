<script lang="ts">
  import { Sparkles, ArrowUp, Check, LoaderCircle, Play, ListMusic, AlertCircle, RotateCcw, Download, User } from 'lucide-svelte';
  import { api, type AssistantSetup, type YtTrack } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { assistant, stepLabel, type Turn } from '../lib/assistant.svelte';
  import { renderMarkdown } from '../lib/markdown';

  let prompt = $state('');
  let setup = $state<AssistantSetup | null>(null);
  let keyInput = $state('');
  let input = $state<HTMLTextAreaElement>();

  $effect(() => { app.resetTint(); });
  $effect(() => { api.assistantSetup().then((s) => (setup = s)); assistant.listen(); });

  const examples = [
    'A playlist of avant-garde synth music in the style of Caterina Barbieri',
    'Something new that fits what I play most',
    'Artists like my favourites that I don’t have yet',
    'A 40-minute focus mix from my own library',
  ];

  function send(text = prompt) {
    const p = text.trim();
    if (!p || assistant.busy) return;
    prompt = '';
    assistant.ask(p);
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send(); }
  }
  async function saveKey() {
    setup = await api.assistantConfigure('api', keyInput);
    keyInput = '';
  }

  // Cards from what the tools returned.
  type Card =
    | { kind: 'playlist'; id: number; name: string; added: number; downloading: number }
    | { kind: 'artist'; id: string; name: string; related: { id: string; name: string }[] }
    | { kind: 'songs'; title: string; yt: any[]; lib: any[] }
    | { kind: 'playing'; title: string };
  function cards(t: Turn): Card[] {
    const out: Card[] = [];
    const made = t.steps.some((s) => ['create_playlist', 'add_to_playlist'].includes(s.tool) && s.result?.playlistId);
    for (const s of t.steps) {
      const r = s.result;
      if (!r || r.error) continue;
      if ((s.tool === 'create_playlist' || s.tool === 'add_to_playlist') && r.playlistId) {
        out.push({ kind: 'playlist', id: r.playlistId, name: r.name, added: r.addedNow, downloading: r.downloading });
      } else if (s.tool === 'youtube_artist' && r.id) {
        out.push({ kind: 'artist', id: r.id, name: r.name, related: r.relatedArtists ?? [] });
      } else if (s.tool === 'play' && r.playing) {
        out.push({ kind: 'playing', title: r.playing });
      } else if (!made && s.tool === 'search_youtube_music' && r.songs?.length) {
        out.push({ kind: 'songs', title: `YouTube Music: “${s.input?.query}”`, yt: r.songs.slice(0, 8), lib: [] });
      } else if (!made && s.tool === 'search_library' && r.songs?.length) {
        out.push({ kind: 'songs', title: `Your library: “${s.input?.query}”`, yt: [], lib: r.songs.slice(0, 8) });
      }
    }
    // One card per playlist / artist, keeping the latest.
    const seen = new Set<string>();
    return out.reverse().filter((c) => {
      const k = c.kind === 'playlist' ? `p${c.id}` : c.kind === 'artist' ? `a${c.id}` : c.kind === 'songs' ? `s${c.title}` : 'play';
      if (seen.has(k)) return false;
      seen.add(k);
      return true;
    }).reverse();
  }
  const toYt = (s: any): YtTrack => ({ videoId: s.videoId, title: s.title, artists: (s.artists ?? []).map((n: string) => ({ name: n, id: '' })), album: s.album ?? '', albumId: s.albumId ?? '', durationSec: s.durationSec ?? 0, year: s.year ?? null, trackNo: null, thumbnail: '', available: true } as YtTrack);
  async function playPlaylist(id: number) {
    const tracks = await api.playlistTracks(id);
    if (tracks.length) api.playTracks(tracks.map((t) => t.id), 0);
    else app.notify('Its songs are still downloading');
  }
  const engineName = (e: string) => (e === 'api' ? 'Claude (API)' : e === 'claude-code' ? 'Claude Code' : '');
</script>

<div class="page">
  <div class="overline">Assistant</div>
  <div class="titlerow">
    <h1><Sparkles size={30} /> Ask for music</h1>
    {#if assistant.turns.length}<button class="pill" disabled={assistant.busy} onclick={() => assistant.reset()}><RotateCcw size={14} /> New conversation</button>{/if}
  </div>

  {#if setup && !setup.engine}
    <div class="setupcard">
      <h3>Connect Claude</h3>
      <p>The assistant uses Claude. Either install <b>Claude Code</b> and sign in (it uses your Claude plan; ryTunes finds it automatically), or paste an <b>Anthropic API key</b> (billed per use at console.anthropic.com).</p>
      <form class="keyrow" onsubmit={(e) => { e.preventDefault(); saveKey(); }}>
        <input type="password" placeholder="sk-ant-…" bind:value={keyInput} autocomplete="off" />
        <button class="pill selected" type="submit" disabled={!keyInput.trim()}>Save key</button>
      </form>
    </div>
  {/if}

  <form class="ask" onsubmit={(e) => { e.preventDefault(); send(); }}>
    <textarea bind:this={input} bind:value={prompt} rows="1" placeholder="Describe a playlist, a mood, or artists you want to explore…" onkeydown={key} disabled={!setup?.engine}></textarea>
    <button class="go" type="submit" title="Ask" disabled={!prompt.trim() || assistant.busy || !setup?.engine}>
      {#if assistant.busy}<LoaderCircle size={18} class="spin" />{:else}<ArrowUp size={18} />{/if}
    </button>
  </form>
  {#if setup?.engine}<div class="via">Using {engineName(setup.engine)} (<button class="lnk" onclick={() => app.navigate({ page: 'settings' })}>change</button>) · knows your library and listening history · YouTube songs it picks are downloaded into your library</div>{/if}

  {#if !assistant.turns.length}
    <div class="examples">
      {#each examples as ex (ex)}<button class="pill" disabled={!setup?.engine} onclick={() => send(ex)}>{ex}</button>{/each}
    </div>
  {/if}

  {#each assistant.turns as t (t.id)}
    <section class="turn">
      <div class="q"><User size={14} /> {t.prompt}</div>
      {#if t.steps.length || !t.done}
        <div class="steps">
          {#each t.steps as s, i (i)}
            <span class="step" class:fail={s.result?.error}>
              {#if s.result === undefined}<LoaderCircle size={12} class="spin" />{:else if s.result?.error}<AlertCircle size={12} />{:else}<Check size={12} />{/if}
              {stepLabel(s)}
            </span>
          {/each}
          {#if !t.done && !t.steps.length}<span class="step"><LoaderCircle size={12} class="spin" /> Thinking…</span>{/if}
        </div>
      {/if}

      {#if t.texts.length}<div class="a">{@html renderMarkdown(t.texts.join('\n\n'))}</div>{/if}

      {#each cards(t) as c, i (i)}
        {#if c.kind === 'playlist'}
          <div class="card pl">
            <span class="plicon"><ListMusic size={26} /></span>
            <div class="ctext">
              <div class="ct">{c.name}</div>
              <div class="cm">{c.added} {c.added === 1 ? 'song' : 'songs'} ready{#if c.downloading} · <Download size={11} /> {c.downloading} downloading into place{/if}</div>
            </div>
            <button class="pill selected" onclick={() => playPlaylist(c.id)}><Play size={13} fill="currentColor" /> Play</button>
            <button class="pill" onclick={() => app.navigate({ page: 'playlists', id: c.id })}>Open</button>
          </div>
        {:else if c.kind === 'artist'}
          <div class="card artist">
            <button class="aname" onclick={() => app.navigate({ page: 'ytArtist', id: c.id })}>{c.name}</button>
            {#if c.related.length}
              <div class="rel"><span class="cm">Related:</span>
                {#each c.related.slice(0, 10) as r (r.id)}<button class="chip" onclick={() => app.navigate({ page: 'ytArtist', id: r.id })}>{r.name}</button>{/each}
              </div>
            {/if}
          </div>
        {:else if c.kind === 'songs'}
          <div class="card songs">
            <div class="cm">{c.title}</div>
            {#each c.yt as s, j (s.videoId + j)}
              <button class="song" onclick={() => api.ytPlay(c.yt.map(toYt), j)}><Play size={11} fill="currentColor" /> <b>{s.title}</b> <span>{(s.artists ?? []).join(', ')}</span></button>
            {/each}
            {#each c.lib as s, j (s.libraryId)}
              <button class="song" onclick={() => api.playTracks(c.lib.map((x: any) => x.libraryId), j)}><Play size={11} fill="currentColor" /> <b>{s.title}</b> <span>{s.artist}</span></button>
            {/each}
          </div>
        {:else if c.kind === 'playing'}
          <div class="card playing"><Play size={13} fill="currentColor" /> Playing {c.title}</div>
        {/if}
      {/each}

      {#if t.error}<p class="err"><AlertCircle size={14} /> {t.error}</p>{/if}
    </section>
  {/each}
</div>

<style>
  .page { padding: 4px var(--pad-x) 48px; max-width: 980px; }
  .titlerow { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  h1 { font-size: 40px; font-weight: 800; letter-spacing: -1px; margin: 8px 0 18px; display: flex; align-items: center; gap: 12px; }
  h1 :global(svg) { color: #e08a66; }
  .setupcard { background: var(--bg-card); border-radius: 14px; padding: 18px 20px; margin-bottom: 18px; border: 1px solid var(--border-strong); }
  .setupcard h3 { margin: 0 0 6px; }
  .setupcard p { color: var(--text-secondary); font-size: 13px; line-height: 1.5; margin: 0 0 12px; }
  .keyrow { display: flex; gap: 8px; }
  .keyrow input { flex: 1; height: 36px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-strong); padding: 0 10px; outline: none; color: #fff; }
  .ask { display: flex; align-items: flex-end; gap: 10px; padding: 10px 10px 10px 18px; border-radius: 22px; background: var(--bg-input); border: 1px solid var(--border-strong); }
  .ask:focus-within { border-color: rgba(255, 255, 255, 0.35); }
  textarea { flex: 1; resize: none; background: none; border: 0; outline: none; font: inherit; font-size: 15px; line-height: 1.45; color: #fff; padding: 6px 0; field-sizing: content; max-height: 160px; }
  .go { width: 36px; height: 36px; border-radius: 50%; background: #fff; color: #000; display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
  .go:disabled { opacity: 0.35; }
  .via { font-size: 11px; color: var(--text-tertiary); margin: 8px 4px 0; }
  .lnk { text-decoration: underline; color: inherit; font-size: inherit; }
  .examples { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 18px; }
  .turn { margin-top: 26px; padding-top: 18px; border-top: 1px solid var(--border-table-row); }
  .q { display: flex; align-items: center; gap: 8px; font-weight: 700; font-size: 16px; }
  .steps { display: flex; flex-wrap: wrap; gap: 6px; margin: 12px 0; }
  .step { display: inline-flex; align-items: center; gap: 5px; font-size: 11px; color: var(--text-secondary); background: var(--bg-card); padding: 4px 9px; border-radius: 999px; }
  .step.fail { color: var(--accent-badge-text); }
  .card { background: var(--bg-card); border-radius: 12px; padding: 12px 14px; margin-top: 10px; border: 1px solid rgba(255, 255, 255, 0.06); }
  .card.pl { display: flex; align-items: center; gap: 14px; }
  .plicon { width: 54px; height: 54px; border-radius: 10px; background: linear-gradient(135deg, #e08a66, #8b3fd1); display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
  .ctext { flex: 1; min-width: 0; }
  .ct { font-size: 16px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .cm { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; display: inline-flex; align-items: center; gap: 4px; flex-wrap: wrap; }
  .aname { font-size: 16px; font-weight: 700; }
  .aname:hover { text-decoration: underline; }
  .rel { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 8px; }
  .chip { font-size: 12px; padding: 4px 10px; border-radius: 999px; background: var(--bg-control); }
  .chip:hover { background: var(--bg-control-active); }
  .songs { display: flex; flex-direction: column; gap: 2px; }
  .song { display: flex; align-items: center; gap: 8px; text-align: left; font-size: 13px; padding: 5px 4px; border-radius: 6px; min-width: 0; }
  .song:hover { background: rgba(255, 255, 255, 0.05); }
  .song b { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .song span { color: var(--text-tertiary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .playing { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .a { font-size: 14px; line-height: 1.6; color: var(--text-primary, #fff); margin: 10px 0 4px; }
  .a :global(p) { margin: 0 0 8px; }
  .a :global(ul), .a :global(ol) { margin: 0 0 8px; padding-left: 20px; }
  .a :global(code) { font-size: 12px; background: var(--bg-input); padding: 1px 5px; border-radius: 4px; }
  .err { display: flex; align-items: center; gap: 6px; color: var(--accent-badge-text); font-size: 13px; }
  :global(.spin) { animation: spin 1s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
