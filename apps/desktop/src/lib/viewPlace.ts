/*
 * Item 1356 (his words: "if I'm on a certain scrollable section of [Whole] Chat, and then I go into model view and
 * then [Whole] chat back, it should be putting me back into the same section of the scroll … what if messages are
 * sent since, and then how to still find the right spot"). Each view of a chat (Model's view, Whole chat) keeps its
 * own place, anchored to content, not pixels: the turn at the top of the view (its log index, `data-turn`) and how far
 * its top sat from the view's top, or "at the end". Content added above or below since does not move it; a turn
 * gone since (a compaction, an Undo) falls to the nearest surviving one. Memory only, per launch (a relaunch opens
 * at the chat's own remembered place, `scroll.svelte.ts`).
 */

export type ViewPlace = { pinned: true } | { pinned: false; turn: number; offset: number };

const places = new Map<string, ViewPlace>();
const k = (key: string, view: string) => `${key}\u0000${view}`;

export function saveViewPlace(key: string, view: string, p: ViewPlace | null): void {
  if (p) places.set(k(key, view), p);
}
export function viewPlaceOf(key: string, view: string): ViewPlace | null {
  return places.get(k(key, view)) ?? null;
}
/** Tests only. */
export function clearViewPlaces(): void {
  places.clear();
}

/** The place in a scroller now: at the end (within 8 px), else the first `[data-turn]` whose bottom is below the
 *  view's top, and its top's distance from the view's top (negative when it starts above). */
export function placeIn(vp: HTMLElement): ViewPlace | null {
  if (vp.scrollHeight - vp.scrollTop - vp.clientHeight < 8) return { pinned: true };
  const top = vp.getBoundingClientRect().top;
  for (const el of vp.querySelectorAll<HTMLElement>("[data-turn]")) {
    const r = el.getBoundingClientRect();
    if (r.bottom > top + 1) {
      const turn = Number(el.getAttribute("data-turn"));
      if (Number.isFinite(turn)) return { pinned: false, turn, offset: r.top - top };
    }
  }
  return null;
}

/** The turn to put back: `turn` itself when it is still a turn; else the nearest surviving one (the first after it,
 *  or the last before it when none follows); `floor` (the first turn the view draws) when `turn` is under it. Null
 *  with no turns. Pure. */
export function nearestTurn(turns: readonly number[], turn: number, floor: number | null = null): number | null {
  if (turns.length === 0) return null;
  if (floor !== null && turn < floor) return turns.find((t) => t >= floor) ?? turns[turns.length - 1]!;
  if (turns.includes(turn)) return turn;
  return turns.find((t) => t > turn) ?? turns[turns.length - 1]!;
}

/** The scrollTop that puts `el`'s top `offset` px under the view's top. */
export function topFor(vp: HTMLElement, el: HTMLElement, offset: number): number {
  const want = el.getBoundingClientRect().top - vp.getBoundingClientRect().top + vp.scrollTop - offset;
  return Math.max(0, Math.min(want, vp.scrollHeight - vp.clientHeight));
}
