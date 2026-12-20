<script lang="ts">
  // An addon subtitle ("Artist · Album · 24-bit/96 kHz") whose artist and
  // album parts open the addon's artist and album pages.
  import { app } from '../lib/app.svelte';
  import type { AddonItem } from '../lib/api';

  let { addon, text, item = null, links = [] }: { addon: string; text: string; item?: AddonItem | null; links?: { text: string; browse: string }[] } = $props();

  const targets = $derived.by(() => {
    const m = new Map<string, string>();
    for (const l of [...links, ...(item?.subtitleLinks ?? [])]) if (l.text && l.browse && !m.has(l.text)) m.set(l.text, l.browse);
    if (item?.meta?.artist && item.artistBrowse && !m.has(item.meta.artist)) m.set(item.meta.artist, item.artistBrowse);
    if (item?.meta?.album && item.albumBrowse && !m.has(item.meta.album)) m.set(item.meta.album, item.albumBrowse);
    return m;
  });
  // Each part of the subtitle; a part listing several artists ("A, B") is
  // split so each artist opens their own page.
  type Bit = { t: string; browse: string | null };
  const parts = $derived.by((): Bit[][] => {
    if (!text) return [];
    return text.split(' · ').map((t) => {
      if (targets.has(t)) return [{ t, browse: targets.get(t)! }];
      const names = t.split(', ');
      if (names.length > 1 && names.some((n) => targets.has(n))) return names.map((n) => ({ t: n, browse: targets.get(n) ?? null }));
      return [{ t, browse: null }];
    });
  });
  function go(e: Event, browse: string) {
    e.stopPropagation();
    app.navigate({ page: 'addon', id: addon, browse });
  }
</script>

{#each parts as bits, i}{#if i > 0}{' · '}{/if}{#each bits as p, j}{#if j > 0}{', '}{/if}{#if p.browse}<button class="lnk" onclick={(e) => go(e, p.browse!)} ondblclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>{p.t}</button>{:else}{p.t}{/if}{/each}{/each}

<style>
  .lnk { font: inherit; color: inherit; padding: 0; background: none; border: 0; cursor: pointer; }
  .lnk:hover { color: var(--text-primary, #fff); text-decoration: underline; }
</style>
