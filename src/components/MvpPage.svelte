<script lang="ts">
  // mVP: a music video channel made from what you listen to. Videos play back
  // to back; between them an interstitial introduces the next one. Videos are
  // fetched a couple ahead so the channel doesn't stall.
  import { onMount, onDestroy } from 'svelte';
  import { Play, Pause, SkipForward, ThumbsDown, Maximize, Minimize, Volume2, VolumeX, ExternalLink } from 'lucide-svelte';
  import { api, mvp, type MvpVideo } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import { openLink } from '../lib/links';

  const MIN_INTER = 6500; // how long an interstitial stays up, at least
  const PALETTES = [
    { a: '#ff3b4e', b: '#2a0710', ink: '#fff' },
    { a: '#ffd400', b: '#221c00', ink: '#111' },
    { a: '#3d6bff', b: '#06112e', ink: '#fff' },
    { a: '#00e0b0', b: '#002a22', ink: '#062019' },
    { a: '#b25cff', b: '#1b0630', ink: '#fff' },
  ];
  const STYLES = ['slab', 'marquee', 'split'] as const;

  let queue = $state<MvpVideo[]>([]); // [current, next, …]
  // ready: waiting for Play. ident: the channel's sting, then interstitials and videos.
  let phase = $state<'ready' | 'ident' | 'inter' | 'video' | 'error'>('ready');
  let error = $state('');
  let ready = $state<Record<string, boolean>>({});
  let urls: Record<string, string> = {};
  let failed = $state<Record<string, string>>({});
  let percent = $state<Record<string, number>>({});
  let count = $state(0); // videos introduced this session: "No. 07"
  let waiting = $state(false); // the interstitial's minimum time is up, still fetching
  let interKey = $state(0);

  let video: HTMLVideoElement | undefined = $state();
  let root: HTMLDivElement | undefined = $state();
  let t = $state(0);
  let dur = $state(0);
  let paused = $state(false);
  let full = $state(false);
  let controls = $state(true);
  let banMenu = $state(false);
  let hideTimer = 0;
  let watchdog = 0;
  let alive = true;

  const cur = $derived(queue[0]);
  const next = $derived(queue[1]);
  const style = $derived(STYLES[(count - 1 + STYLES.length) % STYLES.length]);
  const pal = $derived(PALETTES[(count - 1 + PALETTES.length) % PALETTES.length]);
  const no = $derived(String(count).padStart(2, '0'));

  // Music started from elsewhere in the app: the video steps aside.
  $effect(() => {
    if (app.player.playing && phase === 'video' && video && !video.paused) { video.pause(); paused = true; poke(); }
  });
  // The app's volume (player bar, mute, shortcuts) is mVP's volume too.
  $effect(() => { const v = app.player.volume; if (video) video.volume = v * v; });

  function prepare(v: MvpVideo | undefined) {
    if (!v || ready[v.id] || failed[v.id] !== undefined) return;
    mvp.prepare(v.id).then((u) => { urls[v.id] = u; ready[v.id] = true; }).catch((e) => { failed[v.id] = String(e); });
  }

  async function topUp() {
    if (queue.length >= 4) return;
    try {
      const more = await mvp.next(4);
      const have = new Set(queue.map((v) => v.id));
      queue = [...queue, ...more.filter((v) => !have.has(v.id))];
    } catch (e) {
      if (!queue.length) { error = String(e); if (phase !== 'ready') phase = 'error'; }
    }
  }

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  /** Introduce queue[0], then play it once it's fetched. */
  async function introduce() {
    if (!alive) return;
    if (!queue.length) await topUp();
    if (!queue.length) return;
    const v = queue[0];
    prepare(v); prepare(queue[1]); prepare(queue[2]);
    count += 1; interKey += 1; waiting = false;
    phase = 'inter';
    await sleep(MIN_INTER);
    waiting = true;
    while (alive && !ready[v.id] && failed[v.id] === undefined && queue[0]?.id === v.id) await sleep(200);
    if (!alive || queue[0]?.id !== v.id) return;
    if (failed[v.id] !== undefined) {
      app.notify(`Skipped ${v.artist} – ${v.title}: ${failed[v.id].split('\n')[0]}`);
      queue = queue.slice(1);
      void topUp();
      return introduce();
    }
    phase = 'video';
    t = 0; dur = v.durationSec; paused = false; lastT = -1; stuckFor = 0; reloaded = false;
    poke();
    await Promise.resolve();
    if (video) {
      video.src = urls[v.id];
      video.volume = app.player.volume * app.player.volume;
      video.play().catch(() => { paused = true; });
    }
  }

  /** On to the next video (after one ends, or on Skip). */
  function advance(markSeen = true) {
    const v = queue[0];
    if (v && markSeen) void mvp.seen(v.id);
    video?.pause();
    queue = queue.slice(1);
    void topUp();
    void introduce();
  }

  async function ban(artist: boolean) {
    banMenu = false;
    const v = cur;
    if (!v) return;
    await mvp.ban(v.id, artist ? v.artist : undefined);
    if (artist) queue = [v, ...queue.slice(1).filter((x) => x.artist !== v.artist)];
    app.notify(artist ? `No more ${v.artist} on mVP` : 'You won\'t see that video again');
    advance(false);
  }

  function togglePlay() {
    if (phase !== 'video' || !video) return;
    if (video.paused) { video.play(); paused = false; } else { video.pause(); paused = true; }
    poke();
  }

  async function toggleFull() {
    full = !full;
    try { await mvp.fullscreen(full); } catch { /* window stays as it is */ }
    poke();
  }

  function poke() {
    controls = true;
    clearTimeout(hideTimer);
    hideTimer = window.setTimeout(() => { if (!banMenu && !paused) controls = false; }, 2600);
  }

  function onKey(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || app.prompt) return;
    if (e.code === 'Space') { e.preventDefault(); bar.toggle(); }
    else if (e.code === 'ArrowRight' && phase !== 'ident') { e.preventDefault(); advance(); }
    else if (e.code === 'KeyF') { e.preventDefault(); void toggleFull(); }
    else if (e.code === 'Escape' && full) { e.preventDefault(); void toggleFull(); }
  }

  // If the picture stops moving while playing: reload at the same spot once,
  // then move on.
  let lastT = -1, stuckFor = 0, reloaded = false;
  function checkStuck() {
    if (phase !== 'video' || !video || paused || video.ended) { stuckFor = 0; return; }
    if (video.currentTime !== lastT) { lastT = video.currentTime; stuckFor = 0; return; }
    stuckFor += 1;
    if (stuckFor < 10) return;
    stuckFor = 0;
    if (!reloaded && cur) {
      reloaded = true;
      const at = video.currentTime;
      video.src = urls[cur.id];
      video.addEventListener('loadedmetadata', () => { if (video) video.currentTime = at; }, { once: true });
      video.play().catch(() => {});
    } else {
      app.notify(`${cur?.artist} – ${cur?.title} stopped playing; moving on`);
      advance(false);
    }
  }

  /** Play pressed: the channel starts (and the music steps aside). */
  async function start() {
    if (phase !== 'ready') return;
    if (app.player.playing) void api.togglePause();
    phase = 'ident';
    await Promise.all([queue.length ? null : topUp(), sleep(2400)]);
    if (!alive || phase === 'error') return;
    void introduce();
  }

  // The player bar shows and controls mVP while it's open.
  const bar = $state({
    title: 'mVP', artist: 'Your music video channel', thumbnail: '', playing: false, positionMs: 0, durationMs: 0,
    toggle: () => { if (phase === 'ready') void start(); else togglePlay(); },
    next: () => { if (phase === 'inter' || phase === 'video') advance(); },
    previous: () => { if (phase === 'video' && video) { video.currentTime = 0; video.play().catch(() => {}); paused = false; } },
    seek: (ms: number) => { if (phase === 'video' && video) video.currentTime = ms / 1000; },
  });
  $effect(() => {
    const on = phase === 'inter' || phase === 'video';
    bar.title = on && cur ? cur.title : 'mVP';
    bar.artist = on && cur ? cur.artist : phase === 'ready' ? 'Press play to start the channel' : 'Your music video channel';
    bar.thumbnail = on && cur ? cur.thumbnail : '';
    bar.playing = phase === 'ident' || phase === 'inter' || (phase === 'video' && !paused);
    bar.positionMs = phase === 'video' ? Math.round(t * 1000) : 0;
    bar.durationMs = phase === 'video' ? Math.round(dur * 1000) : 0;
  });

  let offProgress: (() => void) | undefined;
  onMount(() => {
    app.mvp = bar;
    watchdog = window.setInterval(checkStuck, 1000);
    mvp.progress((p) => { percent[p.id] = p.percent; }).then((f) => { if (alive) offProgress = f; else f(); });
    // Line up and start fetching the first videos while the Play button waits.
    void topUp().then(() => { prepare(queue[0]); prepare(queue[1]); });
  });
  onDestroy(() => {
    alive = false;
    if (app.mvp === bar) app.mvp = null;
    offProgress?.();
    clearTimeout(hideTimer);
    clearInterval(watchdog);
    video?.pause();
    if (full) void mvp.fullscreen(false);
  });

  function retry() {
    error = ''; phase = 'ident';
    (async () => { await Promise.all([topUp(), sleep(1200)]); if (phase !== 'error') void introduce(); })();
  }
  const first = $derived(queue[0]);

  // Name tag a few seconds in; "Up next" near the end.
  const showLocator = $derived(phase === 'video' && t > 2.5 && t < 10);
  const showUpNext = $derived(phase === 'video' && !!next && dur > 30 && dur - t < 14 && dur - t > 1);
  const fmt = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const chars = (s: string) => [...s];
  /** Words of a name, each with the index of its first letter (for staggering). */
  const words = (s: string) => { let i = 0; return s.split(/\s+/).filter(Boolean).map((w) => { const at = i; i += w.length + 1; return { w, at }; }); };
  /** A font size that keeps the longest word of a name on one line in `width` (% of the frame). */
  const fit = (s: string, width: number, max: number) => {
    const longest = Math.max(4, ...s.split(/\s+/).map((w) => w.length));
    const lines = Math.ceil(s.length / Math.max(longest, 10));
    return `min(${max}cqw, ${(width / (0.72 * longest)).toFixed(2)}cqw, ${(48 / Math.max(1, lines)).toFixed(1)}cqh)`;
  };
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="mvp" class:full bind:this={root} onmousemove={poke} style:--a={pal.a} style:--b={pal.b} style:--ink={pal.ink}>
  <!-- svelte-ignore a11y_media_has_caption -->
  <video bind:this={video} class:on={phase === 'video'}
         ontimeupdate={() => { if (video) { t = video.currentTime; if (video.duration) dur = video.duration; } }}
         onended={() => advance()} onerror={() => { if (phase === 'video') { console.warn('mvp video error', video?.error?.code, video?.error?.message); app.notify(`Couldn't play ${cur?.artist} – ${cur?.title}`); advance(false); } }}
         onclick={togglePlay} ondblclick={toggleFull}></video>

  {#if phase === 'ready'}
    <div class="ident ready">
      <div class="logo-big"><span>m</span><span>V</span><span>P</span></div>
      <div class="tagline">your music video channel</div>
      <button class="start" onclick={start} title="Start mVP (Space)"><Play size={34} fill="currentColor" /></button>
      <div class="first">
        {#if first}First up: <b>{first.artist}</b> · {first.title}
        {:else if error}{error}
        {:else}Picking videos from what you listen to…{/if}
      </div>
      <div class="scan"></div>
    </div>
  {:else if phase === 'ident'}
    <div class="ident">
      <div class="logo-big"><span>m</span><span>V</span><span>P</span></div>
      <div class="tagline">your music video channel</div>
      <div class="scan"></div>
    </div>
  {:else if phase === 'error'}
    <div class="ident err">
      <div class="logo-big small"><span>m</span><span>V</span><span>P</span></div>
      <p>{error}</p>
      <button class="btn" onclick={retry}>Try again</button>
    </div>
  {:else if phase === 'inter' && cur}
    {#key interKey}
      <div class="inter {style}">
        <div class="bg" style:background-image={`url(${cur.thumbnail})`}></div>
        <div class="grain"></div>

        {#if style === 'slab'}
          <div class="slab-bar"></div>
          <div class="slab-text">
            <div class="kicker">Up next <b>·</b> No. {no}</div>
            <h1 class="artist" style:font-size={fit(cur.artist, 86, 10)}>{#each words(cur.artist) as { w, at }}<span class="word">{#each chars(w) as c, i}<span class="ch" style:animation-delay={`${0.35 + (at + i) * 0.03}s`}>{c}</span>{/each}</span> {/each}</h1>
            <h2 class="title">{cur.title}</h2>
            <div class="why">{cur.why}{cur.year ? ` · ${cur.year}` : ''}</div>
          </div>
        {:else if style === 'marquee'}
          <div class="rows">
            {#each [0, 1, 2, 3, 4] as r}
              <div class="row" class:rev={r % 2 === 1} style:animation-duration={`${18 + r * 3}s`}>
                {#each [0, 1, 2, 3] as _}<span>{cur.artist}</span>{/each}
              </div>
            {/each}
          </div>
          <div class="card">
            <div class="thumb" style:background-image={`url(${cur.thumbnail})`}><div class="no">No. {no}</div></div>
            <div class="pill">Up next</div>
            <h1 class="artist" style:font-size={fit(cur.artist, 40, 4.4)}>{cur.artist}</h1>
            <h2 class="title">{cur.title}</h2>
            <div class="why">{cur.why}</div>
          </div>
        {:else}
          <div class="split-photo" style:background-image={`url(${cur.thumbnail})`}></div>
          <div class="split-field">
            <div class="big-no">{no}</div>
            <div class="split-type">
              <div class="kicker">Up next on mVP</div>
              <h1 class="artist" style:font-size={fit(cur.artist, 40, 7)}>{cur.artist}</h1>
              <h2 class="title">“{cur.title}”</h2>
              <div class="why">{cur.why}</div>
            </div>
          </div>
        {/if}

        <div class="bug">mVP</div>
        <div class="countdown" style:animation-duration={`${MIN_INTER}ms`}></div>
        {#if waiting && !ready[cur.id]}
          <div class="tuning">Tuning in{percent[cur.id] != null ? ` · ${percent[cur.id]}%` : '…'}</div>
        {/if}
      </div>
    {/key}
  {/if}

  {#if phase === 'video' && cur}
    <div class="bug on-video">mVP</div>
    {#if showLocator}
      <div class="locator">
        <div class="loc-bar"></div>
        <div class="loc-text"><b>{cur.artist}</b><span>{cur.title}</span>{#if cur.year}<i>{cur.year}</i>{/if}</div>
      </div>
    {/if}
    {#if showUpNext && next}
      <div class="upnext"><span>Up next</span><b>{next.artist}</b> {next.title}</div>
    {/if}

    <div class="controls" class:show={controls || paused}>
      {#if full}<div class="scrub"><div class="fill" style:width={`${dur ? (t / dur) * 100 : 0}%`}></div></div>{/if}
      <div class="row-c">
        {#if full}
          <!-- The player bar is hidden in full screen: its controls come here. -->
          <button class="ic" onclick={togglePlay} title={paused ? 'Play (Space)' : 'Pause (Space)'}>{#if paused}<Play size={20} />{:else}<Pause size={20} />{/if}</button>
          <button class="ic" onclick={() => advance()} title="Next video (→)"><SkipForward size={20} /></button>
        {/if}
        <div class="now"><b>{cur.artist}</b> <span>{cur.title}</span></div>
        {#if full}<span class="time">{fmt(t)} / {fmt(dur)}</span>{/if}
        <div class="ban-wrap">
          <button class="ic" onclick={() => (banMenu = !banMenu)} title="Not for me"><ThumbsDown size={18} /></button>
          {#if banMenu}
            <div class="ban-menu">
              <button onclick={() => ban(false)}>Not this video</button>
              <button onclick={() => ban(true)}>No more {cur.artist}</button>
            </div>
          {/if}
        </div>
        <button class="ic" onclick={() => openLink(`https://www.youtube.com/watch?v=${cur.id}`)} title="Watch on YouTube"><ExternalLink size={18} /></button>
        {#if full}
          <button class="ic" onclick={() => api.setVolume(app.player.volume > 0 ? 0 : 0.8)} title={app.player.volume > 0 ? 'Mute' : 'Unmute'}>{#if app.player.volume === 0}<VolumeX size={18} />{:else}<Volume2 size={18} />{/if}</button>
          <input class="vol" type="range" min="0" max="1" step="0.01" value={app.player.volume} oninput={(e) => api.setVolume(Number(e.currentTarget.value))} />
        {/if}
        <button class="ic" onclick={toggleFull} title={full ? 'Exit full screen (F)' : 'Full screen (F)'}>{#if full}<Minimize size={18} />{:else}<Maximize size={18} />{/if}</button>
      </div>
    </div>
  {/if}

  {#if phase === 'inter' && cur}
    <button class="skip-inter" onclick={() => advance(false)} title="Skip (→)">Skip <SkipForward size={14} /></button>
  {/if}
</div>

<style>
  .mvp { position: relative; height: 100%; background: #000; overflow: hidden; color: #fff; user-select: none; }
  .mvp.full { position: fixed; inset: 0; z-index: 900; }
  video { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain; background: #000; opacity: 0; transition: opacity 0.5s; }
  video.on { opacity: 1; }

  /* ---- Channel ident ---- */
  .ident { position: absolute; inset: 0; display: grid; place-content: center; justify-items: center; gap: 18px; background: radial-gradient(circle at 50% 45%, #1d0a0e, #000 70%); }
  .logo-big { display: flex; font: 900 168px/0.9 Inter, sans-serif; letter-spacing: -0.06em; }
  .logo-big span { display: inline-block; animation: drop 0.7s cubic-bezier(.2,1.4,.4,1) both; text-shadow: -4px 0 #ff3b4e, 4px 0 #3d6bff; }
  .logo-big span:nth-child(2) { animation-delay: 0.12s; color: #ff3b4e; text-shadow: -4px 0 #ffd400, 4px 0 #3d6bff; font-style: italic; }
  .logo-big span:nth-child(3) { animation-delay: 0.24s; }
  .logo-big.small { font-size: 72px; }
  .tagline { font: 600 15px Inter, sans-serif; letter-spacing: 0.42em; text-transform: uppercase; color: #a6a6ad; animation: fade 0.6s 0.7s both; }
  .start { margin-top: 18px; width: 88px; height: 88px; border-radius: 50%; border: 0; background: #ff3b4e; color: #fff; display: grid; place-items: center; cursor: pointer; padding-left: 6px; box-shadow: 0 0 0 0 rgba(255,59,78,0.5); animation: fade 0.5s 0.9s both, ring 2.2s 1.4s infinite; position: relative; z-index: 1; }
  .start:hover { transform: scale(1.06); }
  .first { font: 500 14px Inter, sans-serif; color: #a6a6ad; min-height: 20px; max-width: 70%; text-align: center; animation: fade 0.5s 1s both; }
  .first b { color: #fff; }
  @keyframes ring { 70% { box-shadow: 0 0 0 22px rgba(255,59,78,0) } 100% { box-shadow: 0 0 0 0 rgba(255,59,78,0) } }
  .scan { position: absolute; inset: 0; background: repeating-linear-gradient(0deg, rgba(255,255,255,0.035) 0 1px, transparent 1px 3px); pointer-events: none; }
  .err p { max-width: 520px; text-align: center; color: #c9c9ce; font-size: 15px; line-height: 1.5; margin: 0; }
  .btn { background: #ff3b4e; color: #fff; border: 0; border-radius: 999px; padding: 10px 22px; font: 600 14px Inter, sans-serif; cursor: pointer; }

  /* ---- Interstitials ---- */
  .inter { position: absolute; inset: 0; overflow: hidden; background: var(--b); animation: fade 0.35s both; container-type: size; }
  .bg { position: absolute; inset: -60px; background-size: cover; background-position: center; filter: blur(34px) saturate(1.4) brightness(0.45); transform: scale(1.1); animation: drift 9s ease-out both; }
  .grain { position: absolute; inset: 0; pointer-events: none; opacity: 0.5; background: repeating-linear-gradient(0deg, rgba(0,0,0,0.25) 0 1px, transparent 1px 3px); }
  .kicker { font: 800 15px Inter, sans-serif; letter-spacing: 0.3em; text-transform: uppercase; }
  .kicker b { color: var(--a); }
  .artist { margin: 0; font: 900 clamp(56px, 9vw, 150px)/0.88 Inter, sans-serif; letter-spacing: -0.045em; text-transform: uppercase; }
  .title { margin: 0; font: 500 clamp(22px, 2.6vw, 38px)/1.15 Inter, sans-serif; letter-spacing: -0.01em; }
  .why { font: 600 14px Inter, sans-serif; color: rgba(255,255,255,0.7); letter-spacing: 0.04em; }
  .bug { position: absolute; right: 34px; bottom: 30px; font: 900 30px Inter, sans-serif; letter-spacing: -0.06em; color: #fff; opacity: 0.9; text-shadow: -2px 0 var(--a), 2px 0 #3d6bff; }
  .bug.on-video { top: 26px; bottom: auto; right: 30px; font-size: 22px; opacity: 0.55; text-shadow: none; }
  .countdown { position: absolute; left: 0; bottom: 0; height: 5px; background: var(--a); animation: count linear both; transform-origin: left; }
  .tuning { position: absolute; left: 50%; bottom: 26px; transform: translateX(-50%); font: 700 12px Inter, sans-serif; letter-spacing: 0.25em; text-transform: uppercase; color: rgba(255,255,255,0.75); animation: pulse 1.2s infinite; }

  /* Slab: a colour bar wipes across, the name stamps in letter by letter. */
  .slab-bar { position: absolute; left: -10%; top: 50%; width: 120%; height: 46%; transform: translateY(-46%) skewY(-4deg); background: var(--a); mix-blend-mode: multiply; animation: wipe 0.6s cubic-bezier(.7,0,.2,1) both; transform-origin: left; }
  .slab-text { position: absolute; left: 7%; right: 7%; top: 50%; transform: translateY(-50%); display: grid; gap: 18px; }
  .slab .word { display: inline-block; white-space: nowrap; margin-right: 0.24em; }
  .slab .ch { display: inline-block; animation: stamp 0.5s cubic-bezier(.2,1.5,.4,1) both; }
  .slab .title { animation: rise 0.6s 0.9s both; }
  .slab .why, .slab .kicker { animation: rise 0.6s 1.1s both; }
  .slab .kicker { animation-delay: 0.2s; }

  /* Marquee: the name scrolls in outline behind a tilted card. */
  .rows { position: absolute; inset: -10% -20%; display: grid; align-content: center; gap: 0; transform: rotate(-8deg); opacity: 0.9; }
  .row { white-space: nowrap; font: 900 120px/1 Inter, sans-serif; text-transform: uppercase; letter-spacing: -0.04em; color: transparent; -webkit-text-stroke: 2px var(--a); animation: slide linear infinite; }
  .row.rev { animation-direction: reverse; -webkit-text-stroke-color: rgba(255,255,255,0.22); }
  .row span { padding-right: 60px; }
  .card { position: absolute; left: 50%; top: 50%; width: min(560px, 46vw); transform: translate(-50%, -50%) rotate(-2.5deg); background: #0b0b0d; padding: 18px 18px 24px; border-radius: 6px; box-shadow: 0 30px 80px rgba(0,0,0,0.6), 10px 10px 0 var(--a); display: grid; gap: 10px; animation: pop 0.7s cubic-bezier(.2,1.3,.4,1) both; }
  .thumb { aspect-ratio: 16/9; background-size: cover; background-position: center; border-radius: 3px; position: relative; }
  .no { position: absolute; left: 10px; top: 10px; background: var(--a); color: var(--ink); font: 900 13px Inter, sans-serif; padding: 4px 8px; letter-spacing: 0.1em; }
  .pill { justify-self: start; margin-top: 6px; background: var(--a); color: var(--ink); font: 800 11px Inter, sans-serif; letter-spacing: 0.25em; text-transform: uppercase; padding: 5px 10px; border-radius: 999px; }
  .card .artist { font-size: clamp(36px, 4.2vw, 64px); }
  .card .title { font-size: clamp(18px, 1.8vw, 26px); color: #d6d6db; }

  /* Split: a colour field with the running number, the video's frame beside it. */
  .split-photo { position: absolute; inset: 0 0 0 38%; background-size: cover; background-position: center; filter: saturate(1.2); animation: reveal 0.8s cubic-bezier(.7,0,.2,1) both; }
  .split-field { position: absolute; inset: 0 auto 0 0; width: 56%; background: var(--a); color: var(--ink); clip-path: polygon(0 0, 100% 0, 72% 100%, 0 100%); animation: in-left 0.6s cubic-bezier(.7,0,.2,1) both; }
  .big-no { position: absolute; left: 5%; top: 4%; font: 900 300px/0.8 Inter, sans-serif; letter-spacing: -0.08em; opacity: 0.18; }
  .split-type { position: absolute; left: 8%; bottom: 14%; right: 26%; display: grid; gap: 14px; animation: rise 0.6s 0.5s both; }
  .split .artist { font-size: clamp(48px, 6.4vw, 110px); }
  .split .why { color: inherit; opacity: 0.75; }
  .split .kicker b { color: inherit; }

  /* ---- Over the video ---- */
  .locator { position: absolute; left: 48px; bottom: 96px; display: flex; align-items: stretch; animation: loc-in 0.5s cubic-bezier(.2,1,.3,1) both; }
  .loc-bar { width: 8px; background: var(--a); }
  .loc-text { background: rgba(10,10,12,0.82); padding: 12px 20px 13px 16px; display: grid; gap: 2px; backdrop-filter: blur(6px); }
  .loc-text b { font: 900 26px/1.05 Inter, sans-serif; text-transform: uppercase; letter-spacing: -0.02em; }
  .loc-text span { font: 500 17px Inter, sans-serif; color: #d6d6db; }
  .loc-text i { font: 700 12px Inter, sans-serif; font-style: normal; color: var(--a); letter-spacing: 0.15em; }
  .upnext { position: absolute; right: 30px; bottom: 96px; background: rgba(10,10,12,0.82); padding: 10px 16px; font: 500 14px Inter, sans-serif; color: #d6d6db; border-left: 4px solid var(--a); animation: loc-in 0.5s both; max-width: 40%; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .upnext span { font: 800 10px Inter, sans-serif; letter-spacing: 0.25em; text-transform: uppercase; color: var(--a); margin-right: 10px; }
  .upnext b { color: #fff; margin-right: 4px; }

  .controls { position: absolute; left: 0; right: 0; bottom: 0; padding: 40px 24px 16px; background: linear-gradient(transparent, rgba(0,0,0,0.75)); opacity: 0; transition: opacity 0.25s; pointer-events: none; }
  .controls.show { opacity: 1; pointer-events: auto; }
  .scrub { height: 3px; background: rgba(255,255,255,0.2); border-radius: 2px; margin-bottom: 10px; overflow: hidden; }
  .scrub .fill { height: 100%; background: var(--a); }
  .row-c { display: flex; align-items: center; gap: 6px; }
  .ic { width: 36px; height: 36px; display: grid; place-items: center; background: none; border: 0; color: #fff; border-radius: 50%; cursor: pointer; }
  .ic:hover { background: rgba(255,255,255,0.12); }
  .now { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-size: 14px; margin-left: 8px; }
  .now span { color: #a6a6ad; }
  .time { font: 500 12px Inter, sans-serif; color: #a6a6ad; font-variant-numeric: tabular-nums; margin-right: 6px; }
  .vol { width: 90px; accent-color: var(--a); }
  .ban-wrap { position: relative; }
  .ban-menu { position: absolute; bottom: 42px; right: 0; background: #1c1c20; border: 1px solid rgba(255,255,255,0.1); border-radius: 10px; padding: 6px; display: grid; min-width: 250px; max-width: 360px; box-shadow: 0 12px 30px rgba(0,0,0,0.5); }
  .ban-menu button { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; text-align: left; background: none; border: 0; color: #fff; padding: 9px 12px; border-radius: 6px; font: 500 13px Inter, sans-serif; cursor: pointer; }
  .ban-menu button:hover { background: rgba(255,255,255,0.08); }
  .skip-inter { position: absolute; top: 22px; right: 26px; display: flex; align-items: center; gap: 6px; background: rgba(0,0,0,0.35); color: #fff; border: 1px solid rgba(255,255,255,0.25); border-radius: 999px; padding: 6px 12px; font: 600 12px Inter, sans-serif; cursor: pointer; }
  .skip-inter:hover { background: rgba(0,0,0,0.6); }

  @keyframes fade { from { opacity: 0 } }
  @keyframes drop { from { transform: translateY(-60px) scale(1.4); opacity: 0 } }
  @keyframes drift { from { transform: scale(1.25) } to { transform: scale(1.1) } }
  @keyframes wipe { from { transform: translateY(-46%) skewY(-4deg) scaleX(0) } }
  @keyframes stamp { from { transform: translateY(40%) scale(1.6); opacity: 0 } }
  @keyframes rise { from { transform: translateY(18px); opacity: 0 } }
  @keyframes slide { to { transform: translateX(-50%) } }
  @keyframes pop { from { transform: translate(-50%, -40%) rotate(4deg) scale(0.8); opacity: 0 } }
  @keyframes reveal { from { clip-path: inset(0 0 0 100%) } to { clip-path: inset(0 0 0 0) } }
  @keyframes in-left { from { transform: translateX(-100%) } }
  @keyframes count { from { transform: scaleX(1) } to { transform: scaleX(0) } }
  @keyframes pulse { 50% { opacity: 0.4 } }
  @keyframes loc-in { from { transform: translateX(-30px); opacity: 0 } }
</style>
