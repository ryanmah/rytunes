<script lang="ts">
  // Horizontal slider with an always-visible handle. `onchange` fires on release
  // (or on every move when `live` is set); `ondrag` reports the preview value.
  let { value, max = 1, live = false, handle = 12, onchange, ondrag, label = '' }:
    { value: number; max?: number; live?: boolean; handle?: number; label?: string;
      onchange: (v: number) => void; ondrag?: (v: number | null) => void } = $props();

  let el: HTMLDivElement;
  let dragValue = $state<number | null>(null);
  const shown = $derived(dragValue ?? value);
  const pct = $derived(max > 0 ? Math.min(100, Math.max(0, (shown / max) * 100)) : 0);

  function at(e: PointerEvent) {
    const r = el.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * max;
  }
  function down(e: PointerEvent) {
    if (max <= 0) return;
    el.setPointerCapture(e.pointerId);
    dragValue = at(e);
    ondrag?.(dragValue);
    if (live) onchange(dragValue);
  }
  function move(e: PointerEvent) {
    if (dragValue === null) return;
    dragValue = at(e);
    ondrag?.(dragValue);
    if (live) onchange(dragValue);
  }
  function up() {
    if (dragValue === null) return;
    onchange(dragValue);
    dragValue = null;
    ondrag?.(null);
  }
</script>

<div class="slider" bind:this={el} role="slider" aria-label={label} aria-valuenow={shown} aria-valuemax={max} tabindex="-1"
     onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}
     style:--h="{handle}px">
  <div class="track"><div class="fill" style:width="{pct}%"></div></div>
  <div class="knob" style:left="{pct}%"></div>
</div>

<style>
  .slider { position: relative; height: 16px; flex: 1; display: flex; align-items: center; cursor: pointer; touch-action: none; }
  .track { height: 3px; width: 100%; background: var(--track-inactive); border-radius: 3px; overflow: hidden; }
  .fill { height: 100%; background: #fff; }
  .knob {
    position: absolute; top: 50%; width: var(--h); height: var(--h); margin: calc(var(--h) / -2) 0 0 calc(var(--h) / -2);
    background: #fff; border-radius: 50%; box-shadow: 0 0 0 3px rgba(255, 255, 255, 0.14), 0 1px 3px rgba(0, 0, 0, 0.5);
  }
</style>
