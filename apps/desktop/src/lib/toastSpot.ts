// Item 1357 (his words, 2026-12-18: "these notifiactions shoulb e this high bro should be at the bototm"). The passing
// toasts and the waiting notices (one stack in App.svelte) had the corner lift (`cornerAvoid.ts`, removed here): every
// bar near the window's bottom-right — the composer with its chips first — pushed the stack up, so it floated at ~3/4
// height over the Context column. Now the stack has one place, like the "Left it?" card (`cardSpot.ts`): the bottom
// of the chat column (the rightmost pane, never over the Context column or the aside panel), right-aligned in it, its
// bottom just above the pane's composer. It is set when the stack opens and only re-set when the window or the column
// itself is resized (the Context column opening narrows the column); typing, chips, streaming and other page
// mutations never move it. New toasts grow the stack upward from that fixed bottom.

import { columnEl, SPOT_GAP, type Box } from "./cardSpot";

export { SPOT_GAP as TOAST_GAP };

/** The stack's place in viewport px: `right` and `bottom` edges, and the widest it may be. */
export interface ToastSpot {
  right: number;
  bottom: number;
  left: number;
}

/**
 * The floor of a column: the composer's top when the pane has one; otherwise the top of the bars docked at the pane's
 * bottom that he acts on (a note's Save pill or paste progress, `data-corner-avoid`); otherwise the column's bottom.
 * Pure: `bars` are the column's own bars.
 */
export function floorOf(column: Box, composerTop: number | null, bars: readonly Box[]): number {
  if (composerTop != null && composerTop > column.top && composerTop <= column.bottom) return composerTop;
  let floor = column.bottom;
  for (const b of bars) {
    if (b.right - b.left <= 0 || b.bottom - b.top <= 0) continue;
    // Only a bar docked at the bottom (its bottom in the column's lowest 160 px) is a floor; one far up is not.
    if (b.bottom < column.bottom - 160 || b.top <= column.top) continue;
    floor = Math.min(floor, b.top);
  }
  return floor;
}

/** The stack's place for a column and its floor. Pure. */
export function toastSpotFor(column: Box, floor: number): ToastSpot {
  return { right: column.right - SPOT_GAP, bottom: floor - SPOT_GAP, left: column.left + SPOT_GAP };
}

const box = (r: DOMRect): Box => ({ left: r.left, top: r.top, right: r.right, bottom: r.bottom });

/** The spot measured now, or null when there is no pane (the stack then keeps its CSS corner). */
export function measureToastSpot(doc: Document = document): ToastSpot | null {
  const col = columnEl(doc);
  if (!col) return null;
  const cb = box(col.getBoundingClientRect());
  if (cb.right - cb.left <= 0 || cb.bottom - cb.top <= 0) return null;
  const composer = col.querySelector<HTMLElement>(".composer[data-corner-avoid]");
  const bars = composer
    ? []
    : Array.from(col.querySelectorAll<HTMLElement>("[data-corner-avoid]")).map((e) => box(e.getBoundingClientRect()));
  return toastSpotFor(cb, floorOf(cb, composer ? composer.getBoundingClientRect().top : null, bars));
}

/** CSS for the stack (absolute in its offsetParent `parent`, viewport box): right, bottom and max-width in px. Pure. */
export function toastStyle(spot: ToastSpot, parent: Box): { right: number; bottom: number; maxWidth: number } {
  return {
    right: Math.round(parent.right - spot.right),
    bottom: Math.round(parent.bottom - spot.bottom),
    maxWidth: Math.max(0, Math.round(spot.right - spot.left)),
  };
}

/**
 * Places the stack when it opens and watches only for resizes: the window's, and the chat column's own box (the
 * Context column or the aside panel opening or closing). Returns a stop function.
 */
export function watchToastSpot(set: (spot: ToastSpot | null) => void, doc: Document = document): () => void {
  let cur = "";
  const place = () => {
    const spot = measureToastSpot(doc);
    const key = JSON.stringify(spot);
    if (key !== cur) {
      cur = key;
      set(spot);
    }
  };
  place();
  window.addEventListener("resize", place);
  let ro: ResizeObserver | null = null;
  const col = columnEl(doc);
  if (col && typeof ResizeObserver !== "undefined") {
    ro = new ResizeObserver(() => place());
    ro.observe(col);
  }
  return () => {
    window.removeEventListener("resize", place);
    ro?.disconnect();
  };
}

/** The stack's action: writes `--toast-right`, `--toast-bottom` and `--toast-maxw` (px) on the node from its spot,
 *  relative to its offsetParent (the viewport when it has none). With no pane the vars are cleared (CSS corner). */
export function toastPlace(node: HTMLElement): { destroy: () => void } {
  const stop = watchToastSpot((spot) => {
    if (!spot) {
      for (const v of ["--toast-right", "--toast-bottom", "--toast-maxw"]) node.style.removeProperty(v);
      return;
    }
    const p = node.offsetParent as HTMLElement | null;
    const parent = p ? box(p.getBoundingClientRect()) : { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight };
    const s = toastStyle(spot, parent);
    node.style.setProperty("--toast-right", `${s.right}px`);
    node.style.setProperty("--toast-bottom", `${s.bottom}px`);
    node.style.setProperty("--toast-maxw", `${s.maxWidth}px`);
  }, node.ownerDocument);
  return { destroy: stop };
}
