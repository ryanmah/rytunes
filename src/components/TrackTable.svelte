<script lang="ts" module>
  export type Col = 'index' | 'title' | 'artist' | 'album' | 'quality' | 'plays' | 'heart' | 'time';
</script>

<script lang="ts">
  // Track list used by every screen. Long lists only render the rows in view
  // (the page's scroll container is `app.scroller`).
  import { onMount } from 'svelte';
  import { AudioLines, Heart, ChevronUp, ChevronDown } from 'lucide-svelte';
  import { fmtTime, quality, type Track } from '../lib/api';
  import { app, type MenuItem, type Route } from '../lib/app.svelte';
  import { trackMenu } from '../lib/menus';
  import Cover from './Cover.svelte';
  import { startRowDrag, justDragged } from '../lib/dragsort';

  let {
    tracks,
    columns = ['index', 'title', 'artist', 'album', 'quality', 'time'],
    thumbs = false,
    header = true,
    sortable = false,
    numbering = 'track',
    onplay,
    reorder,
    extraMenu,
    ondelete,
    playingIndex,
  }: {
    tracks: Track[];
    columns?: Col[];
    thumbs?: boolean;
    header?: boolean;
    sortable?: boolean;
    numbering?: 'track' | 'position';
    onplay: (list: Track[], index: number) => void;
    reorder?: (from: number, to: number) => void;
    extraMenu?: (selected: Track[], indices: number[]) => MenuItem[];
    ondelete?: (indices: number[]) => void;
    /** Highlight this row as playing instead of matching by track id (play queue). */
    playingIndex?: number | null;
  } = $props();

  const widths: Record<Col, string> = {
    index: '44px', title: 'minmax(0,3fr)', artist: 'minmax(0,2fr)', album: 'minmax(0,2fr)',
    quality: '116px', plays: '60px', heart: '40px', time: '60px',
  };
  const labels: Record<Col, string> = {
    index: '#', title: 'Title', artist: 'Artist', album: 'Album', quality: 'Quality', plays: 'Plays', heart: '', time: 'Time',
  };
  // Where a song's artist and album names go: the library's pages, or the
  // YouTube Music, podcast or addon page a non-library song came from.
  function artistRoute(t: Track): Route | null {
    if (t.artistLink) return app.linkRoute(t.artistLink);
    if (t.id > 0 && (t.albumArtist || t.artist)) return { page: 'artist', name: t.albumArtist || t.artist };
    return null;
  }
  function albumRoute(t: Track): Route | null {
    if (!t.album) return null;
    if (t.id > 0) return { page: 'album', id: t.albumId };
    if (t.albumId.startsWith('yt:')) return { page: 'ytAlbum', id: t.albumId.slice(3) };
    if (t.albumId.startsWith('pod:')) return { page: 'podcast', id: Number(t.albumId.slice(4)) };
    if (t.albumId.startsWith('addon:')) return app.sourceRoute(t);
    return null;
  }
  const template = $derived(columns.map((c) => widths[c]).join(' '));
  const rowH = $derived(thumbs ? 44 : 38);

  // ---- sorting -----------------------------------------------------------
  let sortCol = $state<Col | null>(null);
  let sortDir = $state<1 | -1>(1);
  const cmp = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true });
  const list = $derived.by(() => {
    if (!sortCol) return tracks;
    const key: Partial<Record<Col, (a: Track, b: Track) => number>> = {
      title: (a, b) => cmp(a.title, b.title),
      artist: (a, b) => cmp(a.artist, b.artist) || cmp(a.album, b.album) || (a.trackNo ?? 0) - (b.trackNo ?? 0),
      album: (a, b) => cmp(a.album, b.album) || (a.discNo ?? 1) - (b.discNo ?? 1) || (a.trackNo ?? 0) - (b.trackNo ?? 0),
      quality: (a, b) => cmp(a.format, b.format) || (a.sampleRate ?? 0) - (b.sampleRate ?? 0),
      plays: (a, b) => a.playCount - b.playCount,
      time: (a, b) => a.durationMs - b.durationMs,
    };
    const f = key[sortCol];
    return f ? tracks.slice().sort((a, b) => f(a, b) * sortDir) : tracks;
  });
  function sortBy(c: Col) {
    if (!sortable || c === 'index' || c === 'heart') return;
    if (sortCol !== c) { sortCol = c; sortDir = 1; }
    else if (sortDir === 1) sortDir = -1;
    else sortCol = null;
  }

  // ---- selection ---------------------------------------------------------
  let selected = $state<Set<number>>(new Set());
  let anchor = 0;
  $effect(() => { list; selected = new Set(); });
  function click(e: MouseEvent, i: number) {
    if (e.shiftKey) {
      const [a, b] = [Math.min(anchor, i), Math.max(anchor, i)];
      selected = new Set(Array.from({ length: b - a + 1 }, (_, k) => a + k));
    } else if (e.ctrlKey || e.metaKey) {
      const s = new Set(selected);
      s.has(i) ? s.delete(i) : s.add(i);
      selected = s;
      anchor = i;
    } else {
      selected = new Set([i]);
      anchor = i;
    }
  }
  function context(e: MouseEvent, i: number) {
    if (!selected.has(i)) { selected = new Set([i]); anchor = i; }
    const idx = [...selected].sort((a, b) => a - b);
    const sel = idx.map((k) => list[k]);
    app.openMenu(e, trackMenu(sel, extraMenu?.(sel, idx) ?? []));
  }
  function keydown(e: KeyboardEvent) {
    const idx = [...selected].sort((a, b) => a - b);
    if (e.key === 'Enter' && idx.length) onplay(list, idx[0]);
    else if ((e.key === 'Delete' || e.key === 'Backspace') && ondelete && idx.length) { ondelete(idx); selected = new Set(); }
    else if ((e.ctrlKey || e.metaKey) && e.key === 'a') { e.preventDefault(); selected = new Set(list.map((_, k) => k)); }
    else return;
    e.stopPropagation();
  }

  // ---- drag to reorder ---------------------------------------------------
  const canDrag = $derived(!!reorder && !sortCol);
  let dropAt = $state<number | null>(null);
  function pointerDown(e: PointerEvent, i: number) {
    if (canDrag) startRowDrag(e, i, body, (g) => (dropAt = g), (f, t) => reorder!(f, t));
  }

  // ---- virtual scrolling -------------------------------------------------
  const VIRTUAL_MIN = 150;
  let body: HTMLDivElement;
  let range = $state({ start: 0, end: 200 });
  function measure() {
    const sc = app.scroller;
    if (!sc || !body || list.length < VIRTUAL_MIN) { range = { start: 0, end: list.length }; return; }
    const top = body.getBoundingClientRect().top - sc.getBoundingClientRect().top;
    const first = Math.floor(-top / rowH) - 12;
    const count = Math.ceil(sc.clientHeight / rowH) + 24;
    range = { start: Math.max(0, first), end: Math.min(list.length, Math.max(0, first) + count) };
  }
  $effect(() => { list; rowH; app.scroller; queueMicrotask(measure); });
  onMount(() => {
    const sc = app.scroller;
    sc?.addEventListener('scroll', measure, { passive: true });
    window.addEventListener('resize', measure);
    return () => { sc?.removeEventListener('scroll', measure); window.removeEventListener('resize', measure); };
  });
  const visible = $derived(list.slice(range.start, range.end).map((t, k) => ({ t, i: range.start + k })));

  function isPlaying(t: Track, i: number) {
    return playingIndex !== undefined ? playingIndex === i : app.current?.id === t.id;
  }
</script>

<div class="table" role="grid" tabindex="0" onkeydown={keydown} style:--cols={template}>
  {#if header}
    <div class="row header">
      {#each columns as c}
        <button class="cell {c}" class:sortable={sortable && c !== 'index' && c !== 'heart'} onclick={() => sortBy(c)}>
          {labels[c]}
          {#if sortCol === c}{#if sortDir === 1}<ChevronUp size={12} />{:else}<ChevronDown size={12} />{/if}{/if}
        </button>
      {/each}
    </div>
  {/if}
  <div class="body" bind:this={body} style:padding-top="{range.start * rowH}px" style:padding-bottom="{(list.length - range.end) * rowH}px"
       role="rowgroup">
    {#each visible as { t, i } (i + ':' + t.id)}
      {@const playing = isPlaying(t, i)}
      {@const fav = app.isFav(t)}
      <!-- Keyboard handling (Enter, Delete, Ctrl+A) is on the table itself. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div class="row" class:playing class:selected={selected.has(i)} style:height="{rowH}px" role="row" tabindex="-1"
           class:drop-before={dropAt === i} class:drop-after={dropAt === i + 1 && i === list.length - 1}
           data-index={i} class:grab={canDrag} onpointerdown={(e) => pointerDown(e, i)}
           onclick={(e) => !justDragged() && click(e, i)} ondblclick={() => onplay(list, i)} oncontextmenu={(e) => context(e, i)}
           >
        {#each columns as c}
          {#if c === 'index'}
            <span class="cell index tabular">
              {#if playing && app.player.playing}<AudioLines size={14} color="var(--accent)" />
              {:else}{numbering === 'track' ? (t.trackNo ?? i + 1) : i + 1}{/if}
            </span>
          {:else if c === 'title'}
            <span class="cell title">
              {#if thumbs}<span class="thumb"><Cover albumId={t.albumId} url={t.artUrl} radius={3} /></span>{/if}
              <button class="ellipsis tlink" title="Play" onclick={(e) => { e.stopPropagation(); onplay(list, i); }} ondblclick={(e) => e.stopPropagation()}>{t.title}</button>
            </span>
          {:else if c === 'artist'}
            {@const ar = artistRoute(t)}
            <span class="cell artist ellipsis">{#if ar}<button class="tlink" title="Go to artist" onclick={(e) => { e.stopPropagation(); app.navigate(ar); }} ondblclick={(e) => e.stopPropagation()}>{t.artist}</button>{:else}{t.artist}{/if}</span>
          {:else if c === 'album'}
            {@const al = albumRoute(t)}
            <span class="cell album ellipsis">{#if al}<button class="tlink" title="Go to album" onclick={(e) => { e.stopPropagation(); app.navigate(al); }} ondblclick={(e) => e.stopPropagation()}>{t.album}</button>{:else}{t.album}{/if}</span>
          {:else if c === 'quality'}
            <span class="cell quality">{quality(t)}</span>
          {:else if c === 'plays'}
            <span class="cell plays tabular">{t.playCount || ''}</span>
          {:else if c === 'heart'}
            <span class="cell heart">
              <button class:on={fav} title={fav ? 'Remove from favourites' : 'Add to favourites'}
                      onclick={(e) => { e.stopPropagation(); app.setFav([t], !fav); }} ondblclick={(e) => e.stopPropagation()}>
                <Heart size={15} fill={fav ? 'var(--accent)' : 'none'} />
              </button>
            </span>
          {:else if c === 'time'}
            <span class="cell time tabular">{fmtTime(t.durationMs)}</span>
          {/if}
        {/each}
      </div>
    {/each}
  </div>
</div>

<style>
  .table { outline: none; }
  .row {
    display: grid; grid-template-columns: var(--cols); align-items: center; height: 38px; padding: 0 10px;
    font-size: 13px; border-bottom: 1px solid var(--border-table-row); position: relative;
  }
  .body .row:hover { background: rgba(255, 255, 255, 0.04); border-radius: 6px; }
  .row.selected, .body .row.selected:hover { background: rgba(255, 255, 255, 0.08); border-radius: 6px; }
  .row.playing { background: var(--bg-row-playing); border-radius: 6px; }
  .row.playing .title { color: var(--accent); font-weight: 600; }
  .row.grab { cursor: grab; }
  .row.drop-before::before, .row.drop-after::after {
    content: ''; position: absolute; left: 0; right: 0; height: 2px; background: var(--accent); border-radius: 2px;
  }
  .row.drop-before::before { top: -1px; }
  .row.drop-after::after { bottom: -1px; }
  .row.header {
    height: 34px; font-size: 11px; font-weight: 700; letter-spacing: 1.2px; text-transform: uppercase;
    color: var(--text-tertiary); border-bottom: 1px solid var(--border-table-header);
  }
  .header .cell { display: flex; align-items: center; gap: 4px; text-align: left; cursor: default; font: inherit; letter-spacing: inherit; text-transform: inherit; color: inherit; }
  .header .cell.sortable { cursor: pointer; }
  .header .cell.sortable:hover { color: #fff; }
  .header .time, .header .plays { justify-content: flex-end; }
  .cell { min-width: 0; padding-right: 14px; }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; display: block; }
  .index { color: var(--text-secondary); display: flex; align-items: center; }
  .title { display: flex; align-items: center; gap: 12px; font-weight: 500; }
  .thumb { width: 28px; flex-shrink: 0; }
  .artist, .album { color: var(--text-secondary); }
  .quality { color: var(--text-tertiary); font-size: 12px; text-transform: uppercase; white-space: nowrap; }
  .plays, .time { color: var(--text-secondary); text-align: right; padding-right: 0; }
  .heart { display: flex; justify-content: center; padding-right: 0; }
  .heart button { color: var(--text-tertiary); display: inline-flex; opacity: 0; }
  .heart button.on { color: var(--accent); opacity: 1; }
  .row:hover .heart button { opacity: 1; }
  .heart button:hover { color: #fff; }
  .heart button.on:hover { color: var(--accent); }
  .tlink { text-align: left; font: inherit; color: inherit; min-width: 0; cursor: pointer; }
  .tlink:hover { text-decoration: underline; }
  .artist .tlink, .album .tlink { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
