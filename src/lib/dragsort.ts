// Pointer-based row reordering. HTML5 drag-and-drop is unreliable inside
// webviews (Tauri claims it for file drops on Windows), so rows are dragged
// with plain pointer events instead.
//
// Rows inside `container` must carry `data-index`. `onHover` gets the gap the
// row would drop into (0..n) while dragging, `onDrop(from, to)` the final move.

let suppressClick = false;
/** True right after a drag ends, so the row's click handler can ignore it. */
export function justDragged() {
  return suppressClick;
}

export function startRowDrag(
  e: PointerEvent,
  from: number,
  container: HTMLElement,
  onHover: (gap: number | null) => void,
  onDrop: (from: number, to: number) => void,
) {
  if (e.button !== 0 || e.shiftKey || e.ctrlKey || e.metaKey) return;
  const startY = e.clientY;
  let active = false;
  let gap: number | null = null;

  const move = (ev: PointerEvent) => {
    if (!active) {
      if (Math.abs(ev.clientY - startY) < 6) return;
      active = true;
      document.body.classList.add('dragging-rows');
    }
    const rows = [...container.querySelectorAll<HTMLElement>('[data-index]')];
    gap = null;
    for (const r of rows) {
      const b = r.getBoundingClientRect();
      const i = Number(r.dataset.index);
      if (ev.clientY < b.top + b.height / 2) { gap = i; break; }
      gap = i + 1;
    }
    onHover(gap);
  };
  const up = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    document.body.classList.remove('dragging-rows');
    onHover(null);
    if (active && gap !== null) {
      const to = gap > from ? gap - 1 : gap;
      if (to !== from) onDrop(from, to);
      suppressClick = true;
      setTimeout(() => (suppressClick = false), 0);
    }
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', up);
}
