<script lang="ts">
  import { Play, Pause, AudioLines, ChevronRight } from 'lucide-svelte';
  import { api, type AddonInfo, type AddonItem, type AddonSection } from '../lib/api';
  import { app } from '../lib/app.svelte';
  import Cover from './Cover.svelte';
  import AddonSubtitle from './AddonSubtitle.svelte';
  import { linkItems } from '../lib/links';
  import { findIn } from '../lib/menus';
  import type { MenuItem } from '../lib/app.svelte';

  let { addon, sections = $bindable(), context = '', here = '' }: { addon: AddonInfo; sections: AddonSection[]; context?: string; here?: string } = $props();
  let loadingMore = $state<number | null>(null);

  const pathOf = (it: AddonItem) => (!it.play ? '' : it.play.via === 'ytdlp' ? `ytdl:${it.play.url}` : it.live ? `stream:${it.play.url}` : `url:${it.play.url}`);
  const isCurrent = (it: AddonItem) => !!it.play && app.current?.path === pathOf(it);
  const day = (d: string) => {
    if (!d) return '';
    const t = new Date(/^\d{4}-\d{2}-\d{2}$/.test(d) ? `${d}T12:00` : d);
    return isNaN(+t) ? d : t.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
  };
  const dur = (s: number) => (s >= 3600 ? `${Math.floor(s / 3600)} hr ${Math.round((s % 3600) / 60)} min` : s ? `${Math.round(s / 60)} min` : '');

  function play(sec: AddonSection, i: number) {
    const it = sec.items[i];
    if (isCurrent(it)) { api.togglePause(); return; }
    // Live streams play alone; archive items queue up the rest of their section.
    const items = it.live ? [it] : sec.items;
    const start = it.live ? 0 : i;
    api.addonPlay(addon.manifest.id, addon.manifest.name, items, start, context || sec.title || addon.manifest.name).catch((e) => app.notify(String(e)));
  }
  // A row's details after its subtitle: date, length, tags.
  const rest = (it: AddonItem) => [day(it.date), dur(it.duration), it.tags.slice(0, 3).join(', ')].filter(Boolean).join(' · ');
  function open(it: AddonItem) {
    if (it.browse) app.navigate({ page: 'addon', id: addon.manifest.id, browse: it.browse });
  }
  function activate(sec: AddonSection, i: number) {
    const it = sec.items[i];
    if (it.browse && !it.live) open(it);
    else if (it.play) play(sec, i);
  }
  async function more(si: number) {
    const sec = sections[si];
    if (!sec.more) return;
    if (sec.layout !== 'rows') { app.navigate({ page: 'addon', id: addon.manifest.id, browse: sec.more }); return; }
    loadingMore = si;
    try {
      const p = await api.addonPage(addon.manifest.id, 'browse', sec.more);
      const next = p.sections[0];
      const have = new Set(sec.items.map((x) => x.id));
      const added = (next?.items ?? []).filter((x) => !have.has(x.id));
      // Stop offering more when a page brings nothing new.
      sections[si] = { ...sec, items: [...sec.items, ...added], more: added.length ? (next?.more ?? null) : null };
    } catch (e) { app.notify(String(e)); }
    finally { loadingMore = null; }
  }
  // Whether a browse id is the page being shown ("album:1" and "bought:1" are
  // the same album).
  const samePage = (b: string) => !!here && (b === here || b.slice(b.indexOf(':')) === here.slice(here.indexOf(':')));
  // What an item is, for Find in: a song (playable, with details), an album
  // (opens a page and has album details) or an artist (opens their own page).
  function kindOf(it: AddonItem): 'song' | 'album' | 'artist' | null {
    if (it.live) return null;
    if (it.play && it.meta) return 'song';
    if (!it.play && it.browse && it.meta?.album) return 'album';
    if (!it.play && it.browse && it.browse === it.artistBrowse) return 'artist';
    return null;
  }
  // The same menu YouTube Music songs have: play, queue, download, go to, link.
  function menu(e: MouseEvent, sec: AddonSection, i: number) {
    const it = sec.items[i];
    const name = addon.manifest.name;
    const ctx = context || sec.title || name;
    const go = (browse: string) => app.navigate({ page: 'addon', id: addon.manifest.id, browse });
    const queue = (next: boolean) => api.addonEnqueue(addon.manifest.id, name, [it], ctx, next)
      .then(() => app.notify(next ? 'Playing next' : 'Added to queue')).catch((err) => app.notify(String(err)));
    const items: MenuItem[] = [];
    if (it.play) {
      items.push({ label: isCurrent(it) && app.player.playing ? 'Pause' : 'Play', action: () => play(sec, i) });
      if (!it.live) items.push({ label: 'Play next', action: () => queue(true) }, { label: 'Add to queue', action: () => queue(false) });
    }
    if (it.download) items.push({ separator: true }, { label: 'Download to library', action: () => download([it]) });
    const kind = kindOf(it);
    const nav: MenuItem[] = [];
    if (it.albumBrowse) nav.push({ label: 'Go to album', action: () => go(it.albumBrowse!) });
    if (it.artistBrowse) nav.push({ label: it.meta || kind === 'artist' ? 'Go to artist' : 'Go to show', action: () => go(it.artistBrowse!) });
    if (it.browse && it.browse !== it.artistBrowse && it.browse !== it.albumBrowse) nav.push({ label: kind === 'album' ? 'Go to album' : 'Open', action: () => open(it) });
    // Find the same song, album or artist in the library, YouTube Music and other addons.
    const from = `addon:${addon.manifest.id}` as const;
    const who = it.meta?.artist || it.meta?.albumArtist || '';
    if (kind === 'song') nav.push({ label: 'Find in', submenu: findIn(`${who} ${it.title}`.trim(), 'songs', { from }) });
    if (kind === 'album') nav.push({ label: 'Find in', submenu: findIn(`${who} ${it.meta?.album || it.title}`.trim(), 'albums', { from }) });
    if (kind === 'artist') nav.push({ label: 'Find in', submenu: findIn(it.title, 'artists', { from }) });
    if (kind !== 'artist' && who) nav.push({ label: `Find ${who} in`, submenu: findIn(who, 'artists', { from }) });
    if (it.link) nav.push(...linkItems(it.link, `Open on ${name}`));
    if (nav.length) items.push({ separator: true }, ...nav);
    if (items.length) app.openMenu(e, items);
  }
  function download(items: AddonItem[]) {
    api.addonDownload(addon.manifest.id, items).then((n) => app.notify(`Downloading ${n} ${n === 1 ? 'song' : 'songs'}`)).catch((e) => app.notify(String(e)));
  }
</script>

{#each sections as sec, si (si)}
  <section>
    {#if sec.title}
      <div class="sechead">
        <h2>{sec.title}</h2>
        {#if sec.more && sec.layout !== 'rows'}<button class="see" onclick={() => more(si)}>{sec.moreLabel ?? 'See all'} <ChevronRight size={14} /></button>{/if}
      </div>
    {/if}

    {#if sec.layout === 'live'}
      <div class="live">
        {#each sec.items as it, i (`${i}:${it.id}`)}
          {@const cur = isCurrent(it)}
          <div class="lcard" class:cur role="button" tabindex="0" onclick={() => play(sec, i)} onkeydown={(e) => e.key === 'Enter' && play(sec, i)} oncontextmenu={(e) => menu(e, sec, i)}>
            {#if it.image}<img class="bg" src={it.image} alt="" referrerpolicy="no-referrer" onerror={(e) => ((e.currentTarget as HTMLImageElement).style.display = "none")} />{/if}
            <div class="shade"></div>
            <div class="lbody">
              <div class="lt"><span class="badge-live">● LIVE</span> {it.title}</div>
              <div class="now">{it.subtitle}</div>
              {#if it.description}<div class="next">{it.description}</div>{/if}
            </div>
            <span class="lplay">{#if cur && app.player.loading}…{:else if cur && app.player.playing}<Pause size={20} fill="#000" />{:else}<Play size={20} fill="#000" />{/if}</span>
            {#if it.browse}<button class="lopen" onclick={(e) => { e.stopPropagation(); open(it); }}>About the show</button>{/if}
          </div>
        {/each}
      </div>
    {:else if sec.layout === 'cards'}
      <div class="grid">
        {#each sec.items as it, i (`${i}:${it.id}`)}
          {@const cur = isCurrent(it)}
          <div class="card" role="button" tabindex="0" onclick={() => activate(sec, i)} onkeydown={(e) => e.key === 'Enter' && activate(sec, i)} oncontextmenu={(e) => menu(e, sec, i)}>
            <div class="art">
              <Cover url={it.image} radius={8} />
              {#if it.play}
                <button class="fab" title={cur && app.player.playing ? 'Pause' : 'Play'} onclick={(e) => { e.stopPropagation(); play(sec, i); }}>
                  {#if cur && app.player.playing}<Pause size={16} fill="#000" />{:else}<Play size={16} fill="#000" />{/if}
                </button>
              {/if}
              {#if it.live}<span class="tag-live">LIVE</span>{/if}
            </div>
            <div class="t" class:accent={cur}>{it.title}</div>
            <div class="m">{#if it.subtitle}<AddonSubtitle addon={addon.manifest.id} text={it.subtitle} item={it} />{:else}{day(it.date)}{/if}</div>
          </div>
        {/each}
      </div>
    {:else}
      <div class="rows">
        {#each sec.items as it, i (`${i}:${it.id}`)}
          {@const cur = isCurrent(it)}
          <div class="row" class:cur class:off={!it.play && !it.browse} role="button" tabindex="0" ondblclick={() => it.play && play(sec, i)} oncontextmenu={(e) => menu(e, sec, i)}>
            <button class="rimg" disabled={!it.play} title={it.play ? 'Play' : 'No audio for this one'} onclick={() => play(sec, i)}>
              <Cover url={it.image} radius={6} />
              {#if it.play}<span class="ov">{#if cur && app.player.loading}…{:else if cur && app.player.playing}<Pause size={16} fill="#fff" />{:else}<Play size={16} fill="#fff" />{/if}</span>{/if}
            </button>
            <div class="rbody">
              {#if it.browse}<button class="rt link" onclick={() => open(it)}>{#if cur && app.player.playing}<AudioLines size={13} color="var(--accent)" /> {/if}{it.title}</button>
              {:else if it.play && it.albumBrowse && !samePage(it.albumBrowse)}<button class="rt link" title="Go to album" onclick={(e) => { e.stopPropagation(); app.navigate({ page: 'addon', id: addon.manifest.id, browse: it.albumBrowse! }); }} ondblclick={(e) => e.stopPropagation()}>{#if cur && app.player.playing}<AudioLines size={13} color="var(--accent)" /> {/if}{it.title}</button>
              {:else if it.play}<button class="rt link" title="Play" onclick={(e) => { e.stopPropagation(); play(sec, i); }} ondblclick={(e) => e.stopPropagation()}>{#if cur && app.player.playing}<AudioLines size={13} color="var(--accent)" /> {/if}{it.title}</button>
              {:else}<div class="rt">{it.title}</div>{/if}
              <div class="rm"><AddonSubtitle addon={addon.manifest.id} text={it.subtitle} item={it} />{#if it.subtitle && rest(it)}{' · '}{/if}{rest(it)}{#if !it.play && !it.browse} · no audio{/if}</div>
              {#if it.description}<div class="rd">{it.description}</div>{/if}
            </div>
          </div>
        {/each}
      </div>
      {#if sec.more}
        <button class="pill loadmore" disabled={loadingMore === si} onclick={() => more(si)}>{loadingMore === si ? 'Loading…' : (sec.moreLabel ?? 'Load more')}</button>
      {/if}
    {/if}
  </section>
{/each}

<style>
  section { margin-top: 28px; }
  .sechead { display: flex; align-items: baseline; justify-content: space-between; gap: 16px; }
  h2 { font-size: 22px; font-weight: 800; margin: 0 0 14px; }
  .see { display: inline-flex; align-items: center; gap: 2px; font-size: 13px; font-weight: 600; color: var(--text-secondary); }
  .see:hover { color: #fff; }
  .live { display: grid; grid-template-columns: repeat(auto-fill, minmax(380px, 1fr)); gap: 14px; }
  .lcard { position: relative; height: 200px; border-radius: 14px; overflow: hidden; background: var(--bg-card); cursor: pointer; border: 1px solid rgba(255, 255, 255, 0.08); }
  .lcard.cur { border-color: var(--accent); }
  .bg { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .shade { position: absolute; inset: 0; background: linear-gradient(180deg, rgba(0, 0, 0, 0.1) 0%, rgba(0, 0, 0, 0.82) 75%); }
  .lbody { position: absolute; left: 18px; right: 80px; bottom: 16px; }
  .lt { font-size: 13px; font-weight: 800; letter-spacing: 0.5px; display: flex; align-items: center; gap: 8px; }
  .badge-live { background: var(--accent); color: #fff; font-size: 10px; padding: 2px 7px; border-radius: 4px; letter-spacing: 1px; }
  .now { font-size: 20px; font-weight: 800; margin-top: 6px; line-height: 1.2; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .next { font-size: 12px; color: rgba(255, 255, 255, 0.7); margin-top: 6px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .lplay { position: absolute; right: 18px; bottom: 18px; width: 48px; height: 48px; border-radius: 50%; background: #fff; display: flex; align-items: center; justify-content: center; color: #000; font-weight: 800; }
  .lopen { position: absolute; top: 14px; right: 14px; font-size: 11px; font-weight: 600; padding: 5px 10px; border-radius: 999px; background: rgba(0, 0, 0, 0.55); color: #fff; }
  .lopen:hover { background: rgba(0, 0, 0, 0.8); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 22px 18px; }
  .card { cursor: pointer; min-width: 0; }
  .art { position: relative; }
  .fab { position: absolute; right: 8px; bottom: 8px; width: 38px; height: 38px; border-radius: 50%; background: #fff; display: none; align-items: center; justify-content: center; box-shadow: 0 6px 16px rgba(0, 0, 0, 0.4); }
  .card:hover .fab { display: flex; }
  .tag-live { position: absolute; top: 8px; left: 8px; background: var(--accent); color: #fff; font-size: 10px; font-weight: 800; letter-spacing: 1px; padding: 2px 6px; border-radius: 4px; }
  .t { font-size: 14px; font-weight: 600; margin-top: 10px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .t.accent { color: var(--accent); }
  .m { font-size: 12px; color: var(--text-tertiary); margin-top: 3px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .rows { display: flex; flex-direction: column; }
  .row { display: flex; gap: 14px; padding: 10px; border-bottom: 1px solid var(--border-table-row); border-radius: 8px; align-items: flex-start; }
  .row:hover { background: rgba(255, 255, 255, 0.04); }
  .row.cur { background: var(--bg-row-playing); }
  .row.off { opacity: 0.55; }
  .rimg { width: 64px; flex-shrink: 0; position: relative; }
  .ov { position: absolute; inset: 0; display: none; align-items: center; justify-content: center; background: rgba(0, 0, 0, 0.5); border-radius: 6px; font-weight: 800; }
  .rimg:hover .ov, .cur .ov { display: flex; }
  .rbody { flex: 1; min-width: 0; }
  .rt { font-size: 14px; font-weight: 600; text-align: left; display: flex; align-items: center; gap: 6px; }
  .rt.link:hover { text-decoration: underline; }
  .cur .rt { color: var(--accent); }
  .rm { font-size: 12px; color: var(--text-tertiary); margin-top: 4px; }
  .rd { font-size: 12px; color: var(--text-secondary); margin-top: 5px; line-height: 1.4; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .loadmore { margin-top: 14px; }
</style>
