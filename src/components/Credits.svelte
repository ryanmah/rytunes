<script lang="ts">
  import { ChevronDown } from 'lucide-svelte';
  import { link } from '../lib/links';
  import { creditGroups } from '../lib/creditsInfo';
  import credits from '../lib/credits.json';
  import FilterField from './FilterField.svelte';

  type Comp = { name: string; version: string; license: string; url: string; kind: string };
  const all: Comp[] = [
    ...credits.crates.map((c) => ({ ...c, kind: 'Rust crate' })),
    ...credits.npm.map((c) => ({ ...c, kind: 'npm package' })),
  ];
  let showAll = $state(false);
  let filter = $state('');
  const shown = $derived.by(() => {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean);
    return words.length ? all.filter((c) => words.every((w) => `${c.name} ${c.license}`.toLowerCase().includes(w))) : all;
  });
</script>

<div class="credits">
  <h2>Credits</h2>
  <p class="intro">ryTunes is built on open-source software and open data. Thank you to everyone who makes it.</p>
  {#each creditGroups as g (g.title)}
    <h3>{g.title}</h3>
    {#if g.intro}<p class="gintro">{g.intro}</p>{/if}
    <div class="items">
      {#each g.items as c (c.name + c.url)}
        <div class="item">
          <div class="top"><button class="name" use:link={c.url}>{c.name}</button><span class="lic">{c.license}</span></div>
          <div class="note">{c.note}</div>
        </div>
      {/each}
    </div>
  {/each}

  <button class="pill small allbtn" onclick={() => (showAll = !showAll)}>
    All {all.length} components and their licenses <ChevronDown size={13} style={showAll ? 'transform: rotate(180deg)' : ''} />
  </button>
  {#if showAll}
    <div class="allhead"><FilterField bind:value={filter} placeholder="Filter by name or license" /><span class="count">{shown.length} shown</span></div>
    <div class="table">
      {#each shown as c (c.kind + c.name + c.version)}
        <div class="row">
          <button class="cname" use:link={c.url}>{c.name}</button>
          <span class="ver">{c.version}</span>
          <span class="clic">{c.license}</span>
          <span class="kind">{c.kind}</span>
        </div>
      {/each}
    </div>
    <p class="gintro">Each component’s license text is in its source, at the link.</p>
  {/if}
</div>

<style>
  .intro, .gintro { font-size: 13px; color: var(--text-secondary); margin: 0 0 10px; line-height: 1.5; }
  .gintro { font-size: 12px; color: var(--text-tertiary); }
  h3 { font-size: 13px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.6px; color: var(--text-tertiary); margin: 22px 0 10px; }
  .items { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 8px; }
  .item { background: var(--bg-input); border-radius: 10px; padding: 10px 12px; min-width: 0; }
  .top { display: flex; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  .name { font-weight: 700; font-size: 14px; color: #fff; text-align: left; }
  .name:hover, .cname:hover { text-decoration: underline; }
  .lic { font-size: 11px; color: var(--text-tertiary); }
  .note { font-size: 12px; color: var(--text-secondary); margin-top: 4px; line-height: 1.45; }
  .allbtn { margin-top: 22px; }
  .allhead { display: flex; align-items: center; gap: 12px; margin: 14px 0 8px; }
  .count { font-size: 12px; color: var(--text-tertiary); }
  .table { max-height: 420px; overflow: auto; border-radius: 10px; background: var(--bg-input); padding: 4px 0; }
  .row { display: grid; grid-template-columns: minmax(0, 2fr) 90px minmax(0, 2fr) 100px; gap: 12px; padding: 5px 12px; font-size: 12px; align-items: center; }
  .row:nth-child(odd) { background: rgba(255, 255, 255, 0.02); }
  .cname { text-align: left; color: #fff; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .ver, .kind { color: var(--text-tertiary); }
  .clic { color: var(--text-secondary); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
</style>
