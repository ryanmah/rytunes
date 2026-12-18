<script lang="ts">
  // Library fixes Claude suggested: the user ticks what to apply.
  import { Wrench, Check, X, LoaderCircle } from 'lucide-svelte';
  import { api, type CleanupProposal, type ProposalChange } from '../lib/api';
  import { app } from '../lib/app.svelte';

  let { proposal, onchange }: { proposal: CleanupProposal; onchange?: () => void } = $props();
  let picked = $state<boolean[]>([]);
  let busy = $state(false);
  let result = $state('');
  $effect(() => { picked = proposal.body.changes.map(() => true); });

  const FIELD: Record<string, string> = { title: 'title', artist: 'artist', albumArtist: 'album artist', album: 'album', year: 'year', trackNo: 'track number' };
  function describe(c: ProposalChange) {
    if (c.kind === 'remove') return c.tracks.length === 1 ? 'Delete this copy' : `Delete ${c.tracks.length} songs`;
    const sets = Object.entries(c.set ?? {}).map(([k, v]) => `${FIELD[k] ?? k} → “${v}”`).join(', ');
    return `Set ${sets} on ${c.tracks.length === 1 ? '1 song' : `${c.tracks.length} songs`}`;
  }
  const detail = (t: ProposalChange['tracks'][number]) =>
    [t.format, t.bitrateKbps ? `${t.bitrateKbps} kbps` : '', t.fromYoutube ? 'YouTube download' : '', t.file ?? ''].filter(Boolean).join(' · ');
  const count = $derived(picked.filter(Boolean).length);

  async function apply() {
    const removing = proposal.body.changes.some((c, i) => picked[i] && c.kind === 'remove');
    busy = true;
    try {
      const idx = picked.map((p, i) => (p ? i : -1)).filter((i) => i >= 0);
      const r = await api.cleanupApply(proposal.id, idx);
      const parts = [r.retagged && `retagged ${r.retagged}`, r.removed && `moved ${r.removed} to the trash`].filter(Boolean);
      result = (parts.length ? `Done: ${parts.join(', ')}.` : 'Done.') + (r.failed.length ? ` ${r.failed.length} failed: ${r.failed[0]}` : '');
      if (removing || r.retagged) app.refreshSoon();
      onchange?.();
    } catch (e) {
      result = String(e);
    } finally {
      busy = false;
    }
  }
  async function dismiss() {
    await api.cleanupDismiss(proposal.id);
    onchange?.();
  }
</script>

<div class="card prop">
  <div class="top"><Wrench size={15} /> <b>{proposal.body.title}</b>
    {#if proposal.status !== 'open'}<span class="status">{proposal.status === 'applied' ? 'Applied' : 'Dismissed'}</span>{/if}
  </div>
  {#each proposal.body.changes as c, i (i)}
    <label class="change" class:off={!picked[i]} class:done={proposal.status !== 'open'}>
      {#if proposal.status === 'open'}<input type="checkbox" bind:checked={picked[i]} />{/if}
      <div class="body">
        <div class="what" class:danger={c.kind === 'remove'}>{describe(c)}</div>
        {#if c.reason}<div class="why">{c.reason}</div>{/if}
        <ul>
          {#each c.tracks.slice(0, 6) as t (t.libraryId)}
            <li><span class="tt">{t.title}</span> <span class="ta">{t.artist}{t.album ? ` · ${t.album}` : ''}</span> <span class="td">· {detail(t)}</span></li>
          {/each}
          {#if c.tracks.length > 6}<li class="td">and {c.tracks.length - 6} more</li>{/if}
        </ul>
      </div>
    </label>
  {/each}
  {#if proposal.status === 'open'}
    <div class="actions">
      <button class="pill selected" disabled={!count || busy} onclick={apply}>
        {#if busy}<LoaderCircle size={13} class="spin" />{:else}<Check size={13} />{/if} Apply {count === proposal.body.changes.length ? 'all' : `${count} selected`}
      </button>
      <button class="pill" disabled={busy} onclick={dismiss}><X size={13} /> Dismiss</button>
      <span class="hint">Tag changes are written into the files. Deleted songs go to the trash.</span>
    </div>
  {/if}
  {#if result}<p class="result">{result}</p>{/if}
</div>

<style>
  .card { background: var(--bg-card); border-radius: 12px; padding: 12px 14px; margin-top: 10px; border: 1px solid rgba(255, 255, 255, 0.06); }
  .top { display: flex; align-items: center; gap: 8px; font-size: 15px; margin-bottom: 6px; }
  .top :global(svg) { color: #e08a66; }
  .status { margin-left: auto; font-size: 11px; color: var(--text-tertiary); }
  .change { display: flex; gap: 10px; padding: 8px 4px; border-top: 1px solid var(--border-table-row); cursor: pointer; }
  .change.done { cursor: default; }
  .change.off .body { opacity: 0.45; }
  .change input { margin-top: 3px; accent-color: #e08a66; }
  .body { flex: 1; min-width: 0; }
  .what { font-size: 13px; font-weight: 600; }
  .what.danger { color: var(--accent-badge-text); }
  .why { font-size: 12px; color: var(--text-secondary); margin-top: 2px; }
  ul { list-style: none; margin: 4px 0 0; padding: 0; }
  li { font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; line-height: 1.6; }
  .tt { font-weight: 500; }
  .ta, .td { color: var(--text-tertiary); }
  .td { font-size: 11px; }
  .actions { display: flex; align-items: center; gap: 8px; margin-top: 10px; flex-wrap: wrap; }
  .hint { font-size: 11px; color: var(--text-tertiary); }
  .result { font-size: 12px; color: var(--text-secondary); margin: 8px 0 0; }
</style>
