// Item 1328: the bottom-right corner (toasts, waiting notices, the "Left it?" cards) never covers a bar the user acts on.
// Any element that carries `data-corner-avoid` (note Save/Revert, the composer, the change strip, a sheet proposal, a
// paste progress, a subagent's ask card) is measured; the corner stack lifts above the highest one it would overlap.

export interface Box { left: number; top: number; right: number; bottom: number }

/** Width the corner stack can take (a toast is max 22rem; a card a little more) and the resting gap from the edge. */
export const CORNER_W = 392;
export const CORNER_GAP = 12;
const BREATH = 8;
/** A bar counts only if it reaches into this band at the bottom (a bar far up is not in the stack's way). */
const NEAR = 260;

/** Extra px the stack must rise: 0 when nothing is under it. Pure, for tests. */
export function cornerLift(container: Box, bars: Box[]): number {
  const x0 = container.right - CORNER_GAP - CORNER_W;
  let lift = 0;
  for (const b of bars) {
    if (b.right - b.left <= 0 || b.bottom - b.top <= 0) continue;
    if (b.right <= x0 || b.left >= container.right) continue; // not in the corner's columns
    if (b.bottom <= container.bottom - NEAR || b.top >= container.bottom) continue;
    lift = Math.max(lift, container.bottom - b.top + BREATH - CORNER_GAP);
  }
  return Math.max(0, Math.round(lift));
}

/** Watches the page and reports the lift; returns a stop function. */
export function watchCornerLift(container: () => HTMLElement | null, set: (px: number) => void): () => void {
  let raf = 0;
  const run = () => {
    raf = 0;
    const c = container()?.offsetParent as HTMLElement | null;
    if (!c) return set(0);
    const cr = c.getBoundingClientRect();
    const bars = Array.from(document.querySelectorAll<HTMLElement>("[data-corner-avoid]")).map((e) => e.getBoundingClientRect());
    set(cornerLift(cr, bars));
  };
  const queue = () => { if (!raf) raf = window.setTimeout(run, 16); };
  const mo = new MutationObserver(queue);
  mo.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style", "data-corner-avoid"] });
  const ro = new ResizeObserver(queue);
  ro.observe(document.body);
  window.addEventListener("resize", queue);
  queue();
  return () => { mo.disconnect(); ro.disconnect(); window.removeEventListener("resize", queue); if (raf) clearTimeout(raf); };
}
