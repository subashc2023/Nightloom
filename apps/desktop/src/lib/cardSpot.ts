// Item 1340b (his words, 2026-12-18: "bro why the fuck is this shit still flying veerywehre bro"; 1328: "covering
// the save button"; 1340: "bouncing aroudn to diff heights"). Blocker 2762's default: the "Left it?" card never moves
// to dodge things and never covers anything. It has one place — the bottom-right of the chat column (the rightmost
// pane, never over the Context column or the aside panel), just above that pane's composer — fixed when it opens and
// only re-placed when the window itself resizes. If anything is in that place when it opens, or comes into it while
// it is open (a bar, the composer grown by its chips, a Save, an open panel), the card does not lift: it becomes a
// small "Kept warm" chip in the tab strip beside the Needs-you pill, which opens the same card as a popover. The
// lift (`cornerAvoid.ts`) is gone (item 1357: the toasts have their own one place, `toastSpot.ts`).

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** The gap from the column's edge and from the composer's top. */
export const SPOT_GAP = 12;

/** Where the card goes, `w`×`h`, in viewport px: right-aligned in the column, its bottom `SPOT_GAP` above the
 *  composer's top (or the column's bottom when the pane has no composer). Null when the column cannot hold it. Pure. */
export function spotFor(column: Box, composerTop: number | null, w: number, h: number): Box | null {
  const bottom = (composerTop != null && composerTop > column.top && composerTop <= column.bottom ? composerTop : column.bottom) - SPOT_GAP;
  const right = column.right - SPOT_GAP;
  const box = { left: right - w, top: bottom - h, right, bottom };
  if (box.left < column.left + SPOT_GAP || box.top < column.top + SPOT_GAP) return null;
  return box;
}

/** Whether two boxes share any area. Pure. */
export function overlaps(a: Box, b: Box): boolean {
  if (b.right - b.left <= 0 || b.bottom - b.top <= 0) return false;
  return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
}

/** Whether nothing is in the spot. Pure. */
export function spotFree(spot: Box, occupants: readonly Box[]): boolean {
  return !occupants.some((o) => overlaps(spot, o));
}

const box = (r: DOMRect): Box => ({ left: r.left, top: r.top, right: r.right, bottom: r.bottom });

/** The chat column: the rightmost pane of the split (panes are left to right). */
export function columnEl(doc: Document = document): HTMLElement | null {
  const panes = doc.querySelectorAll<HTMLElement>(".split > section.pane");
  return panes.length ? panes[panes.length - 1]! : null;
}

/** What may be in the card's place: every bar that already asked the corner to keep clear (`data-corner-avoid`,
 *  the pane's own composer counted by its top instead), the aside panel, and any full-window
 *  panel (Context, Needs you, Settings overlays). The card itself never counts. */
export function occupants(column: HTMLElement | null, doc: Document = document): Box[] {
  const composer = column?.querySelector<HTMLElement>(".composer[data-corner-avoid]") ?? null;
  const els = doc.querySelectorAll<HTMLElement>("[data-corner-avoid], .settings-overlay, aside.aside-panel");
  const out: Box[] = [];
  for (const el of els) {
    if (el === composer || el.closest("[data-left-card]")) continue;
    out.push(box(el.getBoundingClientRect()));
  }
  // The composer counts where it reaches above the top it had when the spot was set (its chips growing into it).
  if (composer) out.push(box(composer.getBoundingClientRect()));
  return out;
}

/** The spot measured now, or null (no column, or no room). */
export function measureSpot(w: number, h: number, doc: Document = document): Box | null {
  const col = columnEl(doc);
  if (!col) return null;
  const composer = col.querySelector<HTMLElement>(".composer[data-corner-avoid]");
  return spotFor(box(col.getBoundingClientRect()), composer ? composer.getBoundingClientRect().top : null, w, h);
}

export type Placement = { kind: "card"; spot: Box } | { kind: "chip" };

/**
 * Places an opening card and watches its place. `size()` is the card's width and height. `set` is told the
 * placement: once when it opens, again only on a window resize (re-measured, still never lifted) or when something
 * comes into the spot (→ chip, which stays a chip until the card closes). Page mutations — streaming, typing, a
 * rail opening — never move it. Returns a stop function.
 */
export function watchSpot(size: () => { w: number; h: number }, set: (p: Placement) => void, doc: Document = document): () => void {
  let cur: Placement | null = null;
  let timer = 0;
  const place = () => {
    const { w, h } = size();
    const spot = measureSpot(w, h, doc);
    const next: Placement = spot && spotFree(spot, occupants(columnEl(doc), doc)) ? { kind: "card", spot } : { kind: "chip" };
    if (JSON.stringify(next) !== JSON.stringify(cur)) {
      cur = next;
      set(next);
    }
  };
  const check = () => {
    timer = 0;
    if (cur?.kind !== "card") return;
    if (!spotFree(cur.spot, occupants(columnEl(doc), doc))) {
      cur = { kind: "chip" };
      set(cur);
    }
  };
  const queue = () => {
    if (!timer) timer = window.setTimeout(check, 150);
  };
  const resize = () => {
    if (cur?.kind === "card") place();
  };
  place();
  const mo = new MutationObserver(queue);
  mo.observe(doc.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style", "data-corner-avoid"] });
  window.addEventListener("resize", resize);
  return () => {
    mo.disconnect();
    window.removeEventListener("resize", resize);
    if (timer) clearTimeout(timer);
  };
}
