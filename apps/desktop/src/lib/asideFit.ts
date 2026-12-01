/**
 * Item 1055 (his words, 2026-11-30: "I cannot expand or change the size of the aside box by dragging at the corners
 * … at most, it should be one line being taken up by all those things at the bottom … none, until it's like at a
 * decent size to work"). Pure: the floating aside card's resize by its edges and corners, its kept size, and how
 * many control rows its composer may take at a size.
 *
 * - `resizeRect`: the card's rect while a handle is dragged — the grabbed edges follow the pointer, the card never
 *   under `ASIDE_MIN` and never past the bounds (the window, and the chat column across).
 * - `cleanSize` / `fitSize`: a kept size (`aside.size`, written with the thread) checked when read back, and drawn
 *   no larger than the room it is in.
 * - `asideFitRows`: 2 = the full composer (the toolbar and the chip row(s) under it), 1 = one row (⋯ and Send ▾ /
 *   Stop; everything else in the ⋯ menu), 0 = no row (⋯ and Send / Stop sit in the box's own line).
 */

/** A card's kept size, in CSS px. */
export interface AsideSize {
  width: number;
  height: number;
}

/** The smallest card: the head row (36 px), the box at its one line (~44 px) and a few lines of thread. */
export const ASIDE_MIN: AsideSize = { width: 260, height: 160 };

/** Which edges a handle moves. */
export type Edge = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";
export const EDGES: readonly Edge[] = ["n", "s", "e", "w", "ne", "nw", "se", "sw"];

/** The cursor each handle shows. */
export function edgeCursor(e: Edge): string {
  return e === "n" || e === "s" ? "ns-resize" : e === "e" || e === "w" ? "ew-resize" : e === "ne" || e === "sw" ? "nesw-resize" : "nwse-resize";
}

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}
export interface Bounds {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/**
 * The card's rect after the pointer moved (dx, dy) from where `edge` was grabbed on `start`. The opposite edges stay
 * put; the moving ones stop at `min` and at `bounds`.
 */
export function resizeRect(start: Rect, edge: Edge, dx: number, dy: number, bounds: Bounds, min: AsideSize = ASIDE_MIN): Rect {
  let { left, top } = start;
  let right = start.left + start.width;
  let bottom = start.top + start.height;
  if (edge.includes("e")) right = Math.min(bounds.right, Math.max(left + min.width, right + dx));
  if (edge.includes("w")) left = Math.max(bounds.left, Math.min(right - min.width, left + dx));
  if (edge.includes("s")) bottom = Math.min(bounds.bottom, Math.max(top + min.height, bottom + dy));
  if (edge.includes("n")) top = Math.max(bounds.top, Math.min(bottom - min.height, top + dy));
  return { left, top, width: right - left, height: bottom - top };
}

/** A stored size, checked (`asides.ts` reads one back); null when it is not one. */
export function cleanSize(v: unknown): AsideSize | null {
  if (v === null || typeof v !== "object") return null;
  const s = v as Record<string, unknown>;
  const ok = (x: unknown) => typeof x === "number" && Number.isFinite(x) && x > 0;
  if (!ok(s.width) || !ok(s.height)) return null;
  return { width: Math.round(Math.max(ASIDE_MIN.width, s.width as number)), height: Math.round(Math.max(ASIDE_MIN.height, s.height as number)) };
}

/** The kept size drawn in a room `room` (the column's width, the viewport's height less its margins): never larger
 *  than the room, never under the floor unless the room itself is smaller. */
export function fitSize(s: AsideSize, room: { width: number; height: number }): AsideSize {
  const w = room.width > 0 ? Math.min(s.width, room.width) : s.width;
  const h = room.height > 0 ? Math.min(s.height, room.height) : s.height;
  return { width: Math.round(w), height: Math.round(h) };
}

/*
 * The thresholds. Measured 2026-12-01 12:2x AM (the real Composer as an aside's box, Jarvis, WebKit via bin/snap,
 * 1055-shots/measure.png; no cache yet, so no keep-warm or cache chip):
 *   width 440: full 162 px (toolbar 74 — Send wraps under the pickers — plus one chip row 24), one row 93, none 53;
 *   width 600: full 122 px (toolbar 34, chips 24), one row 93, none 53.
 * His shot (1055-shots/his-small-aside-2026-11-30.png, 436 px wide) adds the keep-warm and cache chips, each its own
 * wrapped row (~38 px each): ~245 px full at 440 (inferred from the shot, not measured here). The head is 36 px; a
 * thread needs ~200 px to show an answer's first lines, ~110 px for a few.
 *
 * - full: height ≥ 36 + 245 + 200 ≈ 480 and width ≥ 520 (under ~520 the toolbar and the chips wrap, as at 440);
 * - one row: height ≥ 36 + 93 + 110 ≈ 240;
 * - none below that (the box alone, 53 px; ⋯ and Send ▾ / Stop in its line).
 */
export const FIT_FULL = { width: 520, height: 480 };
export const FIT_ONE = { height: 240 };

/** How many control rows the aside's composer may take in a card or tab of this size; 2 (full) when unmeasured. */
export function asideFitRows(room: { width: number; height: number } | null | undefined): 0 | 1 | 2 {
  if (!room || !(room.width > 0) || !(room.height > 0)) return 2;
  if (room.height >= FIT_FULL.height && room.width >= FIT_FULL.width) return 2;
  if (room.height >= FIT_ONE.height) return 1;
  return 0;
}
