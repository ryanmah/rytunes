<script lang="ts">
  // Edit info and Auto tag for one or more library songs. Changes are only
  // written when Save / Apply is pressed.
  import { X, Search, LoaderCircle, Check } from 'lucide-svelte';
  import { api, type TagCandidate, type TagSet, type Track } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let { tracks, auto }: { tracks: Track[]; auto: boolean } = $props();
  const one = $derived(tracks.length === 1 ? tracks[0] : null);

  type Field = 'title' | 'artist' | 'albumArtist' | 'album' | 'year' | 'trackNo' | 'discNo';
  const FIELDS: { key: Field; label: string; single?: boolean; num?: boolean }[] = [
    { key: 'title', label: 'Title', single: true },
    { key: 'artist', label: 'Artist' },
    { key: 'albumArtist', label: 'Album artist' },
    { key: 'album', label: 'Album' },
    { key: 'year', label: 'Year', num: true },
    { key: 'trackNo', label: 'Track', single: true, num: true },
    { key: 'discNo', label: 'Disc', num: true },
  ];
  const current = (t: Track, k: Field) => String((k === 'title' ? t.title : k === 'artist' ? t.artist : k === 'albumArtist' ? t.albumArtist : k === 'album' ? t.album : k === 'year' ? t.year : k === 'trackNo' ? t.trackNo : t.discNo) ?? '');
  // The shared value, or '' with a "various" hint when the songs differ.
  const shared = (k: Field) => { const v = new Set(tracks.map((t) => current(t, k))); return v.size === 1 ? [...v][0] : null; };
  let values = $state<Record<string, string>>({});
  $effect(() => { values = Object.fromEntries(FIELDS.map((f) => [f.key, shared(f.key) ?? ''])); });
  const shown = $derived(FIELDS.filter((f) => !f.single || one));

  // ---- One song: MusicBrainz suggestions fill the form ----
  let candidates = $state<TagCandidate[] | null>(null);
  let looking = $state(false);
  let lookupError = $state('');
  async function lookUp() {
    if (!one) return;
    looking = true; lookupError = '';
    try { candidates = await api.tagLookup(one.id); if (!candidates.length) lookupError = 'MusicBrainz has nothing that matches this song.'; }
    catch (e) { lookupError = String(e); }
    finally { looking = false; }
  }
  function use(c: TagCandidate) {
    values = { ...values, title: c.title, artist: c.artist, albumArtist: c.albumArtist, album: c.album, year: c.year ? String(c.year) : values.year, trackNo: c.trackNo ? String(c.trackNo) : values.trackNo, discNo: c.discNo ? String(c.discNo) : values.discNo };
  }

  // ---- Several songs: one suggestion each, to review ----
  type Row = { track: Track; best: TagCandidate | null; all: TagCandidate[]; error: string; on: boolean };
  let rows = $state<Row[]>([]);
  let progress = $state(0);
  async function lookUpAll() {
    rows = tracks.map((track) => ({ track, best: null, all: [], error: '', on: false }));
    for (let i = 0; i < tracks.length; i++) {
      progress = i + 1;
      try {
        const c = await api.tagLookup(tracks[i].id);
        rows[i] = { ...rows[i], best: c[0] ?? null, all: c, error: c.length ? '' : 'No match', on: !!c[0] };
      } catch (e) { rows[i] = { ...rows[i], error: String(e) }; }
    }
    progress = 0;
    keepTogether();
  }
  // Songs from one album should land on one release: pick the release most
  // songs can match, and use it wherever a song has it among its suggestions.
  const relKey = (c: TagCandidate) => `${c.albumArtist.toLowerCase()}|${c.album.toLowerCase()}|${c.year ?? ''}`;
  function keepTogether() {
    const votes = new Map<string, number>();
    for (const r of rows) for (const k of new Set(r.all.map(relKey))) votes.set(k, (votes.get(k) ?? 0) + 1);
    const [top, n] = [...votes.entries()].sort((a, b) => b[1] - a[1])[0] ?? ['', 0];
    if (n < 2) return;
    rows = rows.map((r) => { const c = r.all.find((x) => relKey(x) === top); return c ? { ...r, best: c } : r; });
  }
  $effect(() => { if (auto) { if (one) lookUp(); else lookUpAll(); } });

  let saving = $state(false);
  function changes(): TagSet {
    const set: TagSet = {};
    for (const f of shown) {
      const v = values[f.key].trim();
      const before = shared(f.key);
      // Untouched "various" fields and unchanged values are left alone.
      if ((before === null && v === '') || v === (before ?? '')) continue;
      if (f.num) { const n = parseInt(v, 10); if (!isNaN(n) && n > 0) (set as Record<string, number>)[f.key] = n; }
      else if (v) (set as Record<string, string>)[f.key] = v;
    }
    return set;
  }
  async function save() {
    const set = changes();
    if (!Object.keys(set).length) { app.dialog = null; return; }
    saving = true;
    try {
      const r = await api.tagsWrite(tracks.map((t) => t.id), set);
      app.notify(r.failed.length ? `Updated ${r.written}; ${r.failed.length} failed: ${r.failed[0]}` : `Updated ${r.written} ${r.written === 1 ? 'song' : 'songs'}`);
      app.refreshSoon();
      app.dialog = null;
    } catch (e) { app.notify(String(e)); }
    finally { saving = false; }
  }
  async function applyRows() {
    saving = true;
    let n = 0; const failed: string[] = [];
    for (const r of rows.filter((r) => r.on && r.best)) {
      const b = r.best!;
      const set: TagSet = { title: b.title, artist: b.artist, albumArtist: b.albumArtist, album: b.album };
      if (b.year) set.year = b.year;
      if (b.trackNo) set.trackNo = b.trackNo;
      if (b.discNo) set.discNo = b.discNo;
      try { const w = await api.tagsWrite([r.track.id], set); n += w.written; failed.push(...w.failed); } catch (e) { failed.push(String(e)); }
    }
    saving = false;
    app.notify(failed.length ? `Updated ${n}; ${failed.length} failed: ${failed[0]}` : `Updated ${n} ${n === 1 ? 'song' : 'songs'}`);
    app.refreshSoon();
    app.dialog = null;
  }
  const differs = (a: string | number | null | undefined, b: string | number | null | undefined) => String(a ?? '') !== String(b ?? '');
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (app.dialog = null)} />
<div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && (app.dialog = null)}>
  <div class="dlg" role="dialog" aria-modal="true">
    <div class="top">
      <h2>{auto && !one ? 'Auto tag' : one ? 'Edit info' : `Edit ${tracks.length} songs`}</h2>
      <button class="icon-btn" title="Close" onclick={() => (app.dialog = null)}><X size={16} /></button>
    </div>

    {#if auto && !one}
      <p class="note">Suggestions from MusicBrainz, one song at a time (it allows one lookup a second). Untick any that look wrong.</p>
      {#if progress}<p class="note"><LoaderCircle size={12} class="spin" /> Looking up {progress} of {tracks.length}…</p>{/if}
      <div class="rows">
        {#each rows as r, i (r.track.id)}
          <label class="row" class:off={!r.on}>
            <input type="checkbox" bind:checked={rows[i].on} disabled={!r.best} />
            <div class="cur"><b>{r.track.title}</b><span>{r.track.artist} · {r.track.album || '—'}</span></div>
            <div class="sug">
              {#if r.best}
                <b class:chg={differs(r.best.title, r.track.title)}>{r.best.title}</b>
                <span><i class:chg={differs(r.best.artist, r.track.artist)}>{r.best.artist}</i> · <i class:chg={differs(r.best.album, r.track.album)}>{r.best.album}</i>{#if r.best.year} · <i class:chg={differs(r.best.year, r.track.year)}>{r.best.year}</i>{/if}{#if r.best.trackNo} · #{r.best.trackNo}{/if}</span>
              {:else}<span class="muted">{r.error || 'Looking…'}</span>{/if}
            </div>
          </label>
        {/each}
      </div>
      <div class="acts">
        <button class="pill" onclick={() => (app.dialog = null)}>Cancel</button>
        <button class="pill selected" disabled={saving || !!progress || !rows.some((r) => r.on)} onclick={applyRows}>{saving ? 'Writing…' : `Apply ${rows.filter((r) => r.on).length}`}</button>
      </div>
    {:else}
      <form onsubmit={(e) => { e.preventDefault(); save(); }}>
        <div class="grid">
          {#each shown as f (f.key)}
            <label class="f" class:short={f.num}>
              <span>{f.label}</span>
              <input bind:value={values[f.key]} inputmode={f.num ? 'numeric' : 'text'} placeholder={shared(f.key) === null ? 'Various: leave empty to keep' : ''} />
            </label>
          {/each}
        </div>
        {#if one}
          <div class="lookup">
            <button class="pill small" type="button" disabled={looking} onclick={lookUp}>{#if looking}<LoaderCircle size={12} class="spin" />{:else}<Search size={12} />{/if} Look up on MusicBrainz</button>
            {#if lookupError}<span class="muted">{lookupError}</span>{/if}
          </div>
          {#if candidates?.length}
            <div class="cands">
              {#each candidates as c, i (i)}
                <button type="button" class="cand" onclick={() => use(c)}>
                  <b>{c.title}</b><span>{c.artist} · {c.album}{c.year ? ` · ${c.year}` : ''}{c.trackNo ? ` · #${c.trackNo}` : ''}{c.releaseType ? ` · ${c.releaseType}` : ''}</span>
                </button>
              {/each}
            </div>
            <p class="note">Pick one to fill in the form, then Save.</p>
          {/if}
        {/if}
        <p class="note">Changes are written into the {tracks.length === 1 ? "song's file" : "songs' files"}.</p>
        <div class="acts">
          <button class="pill" type="button" onclick={() => (app.dialog = null)}>Cancel</button>
          <button class="pill selected" type="submit" disabled={saving}>{#if saving}Saving…{:else}<Check size={13} /> Save{/if}</button>
        </div>
      </form>
    {/if}
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); z-index: 200; display: flex; align-items: center; justify-content: center; }
  .dlg { width: min(720px, 92vw); max-height: 86vh; overflow-y: auto; background: #17171a; border: 1px solid var(--border-strong); border-radius: 14px; padding: 18px 22px 20px; box-shadow: 0 30px 80px rgba(0, 0, 0, 0.6); }
  .top { display: flex; align-items: center; justify-content: space-between; margin-bottom: 10px; }
  h2 { font-size: 20px; margin: 0; }
  .grid { display: grid; grid-template-columns: 1fr 1fr 1fr; gap: 10px 14px; }
  .f { display: flex; flex-direction: column; gap: 4px; grid-column: span 3; }
  .f.short { grid-column: span 1; }
  .f span { font-size: 12px; font-weight: 600; color: var(--text-secondary); }
  input:not([type='checkbox']) { height: 34px; border-radius: 8px; background: var(--bg-input); border: 1px solid var(--border-subtle); padding: 0 10px; font-size: 13px; outline: none; }
  input:focus { border-color: var(--border-strong); }
  .lookup { display: flex; align-items: center; gap: 10px; margin-top: 14px; }
  .cands { display: flex; flex-direction: column; gap: 4px; margin-top: 8px; max-height: 220px; overflow-y: auto; }
  .cand { text-align: left; padding: 7px 10px; border-radius: 8px; background: var(--bg-control); display: flex; flex-direction: column; gap: 2px; }
  .cand:hover { background: var(--bg-control-active); }
  .cand b, .row b { font-size: 13px; }
  .cand span, .row span { font-size: 12px; color: var(--text-secondary); }
  .note { font-size: 12px; color: var(--text-tertiary); margin: 10px 0 0; display: flex; align-items: center; gap: 6px; }
  .muted { font-size: 12px; color: var(--text-tertiary); }
  .rows { display: flex; flex-direction: column; margin-top: 10px; max-height: 50vh; overflow-y: auto; }
  .row { display: grid; grid-template-columns: 20px 1fr 1fr; gap: 10px; align-items: center; padding: 8px 4px; border-top: 1px solid var(--border-table-row); }
  .row.off .sug { opacity: 0.5; }
  .row input { accent-color: #e08a66; }
  .cur, .sug { display: flex; flex-direction: column; min-width: 0; }
  .cur b, .sug b, .cur span, .sug span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .chg { color: #e8a17f; font-style: normal; }
  i { font-style: normal; }
  .acts { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
</style>
