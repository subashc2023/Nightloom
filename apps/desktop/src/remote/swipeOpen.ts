/**
 * Item 1350 (his words: "why can't I open hamburger menu by swiping right"): a swipe right anywhere on the page pulls
 * the drawer out with the finger, as the Claude and ChatGPT apps do — not only from the 32 px left strip (wave 2C),
 * which Home's layer covered anyway. The drawer's own drag (`drawerDrag` in Remote.svelte) still closes it on a swipe
 * left. Only the gesture lives here: what the drawer shows is the drawer's (item 1347 reworks that separately).
 *
 * The swipe is left alone (the page does what it did) when it starts in something that uses a sideways finger
 * itself: a field or editable text, a range, the drawer or a sheet, the left strip (its own drag), a row marked
 * `data-no-swipe`, or a box scrolled sideways that can still scroll back (a code block or a table scrolled right
 * keeps the swipe for itself until it is back at its start). A drag mostly up or down stays a scroll, and a
 * selection in progress keeps its handles.
 */

/** How far the finger moves before the swipe picks its way (px). */
export const SWIPE_SLOP = 10;
/** How much more sideways than up-or-down a drag must be to be a swipe (dx > ratio × dy). */
export const SWIPE_RATIO = 1.3;

const NO_SWIPE = "input, textarea, select, [contenteditable]:not([contenteditable='false']), [data-no-swipe], .edge, .drawer, .drawer-scrim, .sheet, .p2-sheet, .p2-scrim, .p2-detail, [role='slider'], [role='dialog']";

/** Whether `el` scrolls sideways and has room to go back toward its start (a swipe right would move it). */
export function scrollsBack(el: Element, view: Pick<Window, "getComputedStyle">): boolean {
  if (!(el instanceof HTMLElement)) return false;
  if (el.scrollWidth <= el.clientWidth + 1) return false;
  const ox = view.getComputedStyle(el).overflowX;
  if (ox !== "auto" && ox !== "scroll") return false;
  return el.scrollLeft > 0;
}

/** Whether a swipe that began on `target` belongs to something under it rather than to the drawer. */
export function swipeBlocked(target: EventTarget | null, view: Pick<Window, "getComputedStyle" | "getSelection">): boolean {
  const start = target instanceof Element ? target : target instanceof Node ? target.parentElement : null;
  if (!start) return false;
  if (start.closest(NO_SWIPE)) return true;
  const sel = view.getSelection?.();
  if (sel && !sel.isCollapsed && sel.toString().trim() !== "") return true;
  for (let el: Element | null = start; el && el !== document.documentElement; el = el.parentElement) {
    if (scrollsBack(el, view)) return true;
  }
  return false;
}

export interface SwipeOpenOpts {
  /** Whether a swipe may open the drawer now (closed, no sheet over the page, a host paired). */
  enabled: () => boolean;
  /** The swipe was taken: the drawer's lists can start loading. */
  onstart: () => void;
  /** The finger is `dx` px right of where it went down. */
  onmove: (dx: number) => void;
  /** Let go after `dx` px at `v` px/ms (positive = rightward); `cancelled` when the system took the touch. */
  onend: (dx: number, v: number, cancelled: boolean) => void;
}

/** Listens on `root` (the window) for one-finger swipes right; returns the way to stop listening. */
export function installSwipeOpen(root: Window, opts: SwipeOpenOpts): () => void {
  let state: "idle" | "deciding" | "mine" | "not" = "idle";
  let x0 = 0;
  let y0 = 0;
  let id = -1;
  let target: EventTarget | null = null;
  let trail: { t: number; x: number }[] = [];
  let lastDx = 0;

  // Item 1353: an event with no touch lists (a synthetic `new Event("touchstart")`) is not a finger: ignored.
  const touchOf = (e: TouchEvent): Touch | null => {
    for (const t of Array.from(e.changedTouches ?? [])) if (t.identifier === id) return t;
    return null;
  };
  const start = (e: TouchEvent) => {
    if (!e.touches) return;
    if (e.touches.length !== 1) {
      state = "not";
      return;
    }
    const t = e.touches[0]!;
    id = t.identifier;
    x0 = t.clientX;
    y0 = t.clientY;
    target = e.target;
    trail = [{ t: performance.now(), x: x0 }];
    lastDx = 0;
    state = opts.enabled() ? "deciding" : "not";
  };
  const move = (e: TouchEvent) => {
    if (state === "idle" || state === "not") return;
    const t = touchOf(e);
    if (!t) return;
    const dx = t.clientX - x0;
    const dy = t.clientY - y0;
    if (state === "deciding") {
      if (Math.hypot(dx, dy) < SWIPE_SLOP) return;
      const sideways = dx > 0 && dx > SWIPE_RATIO * Math.abs(dy);
      if (!sideways || !opts.enabled() || swipeBlocked(target, root)) {
        state = "not";
        return;
      }
      state = "mine";
      opts.onstart();
    }
    // Ours now: the page under it does not scroll while the drawer follows the finger.
    if (e.cancelable) e.preventDefault();
    trail.push({ t: performance.now(), x: t.clientX });
    if (trail.length > 12) trail.shift();
    lastDx = Math.max(0, dx);
    opts.onmove(lastDx);
  };
  const speed = () => {
    const now = performance.now();
    const recent = trail.filter((p) => now - p.t <= 100);
    if (recent.length < 2) return 0;
    const a = recent[0]!;
    const b = recent[recent.length - 1]!;
    return b.t > a.t ? (b.x - a.x) / (b.t - a.t) : 0;
  };
  const end = (cancelled: boolean) => (e: TouchEvent) => {
    if (state === "mine" && (touchOf(e) || cancelled)) {
      const t = touchOf(e);
      if (t) trail.push({ t: performance.now(), x: t.clientX });
      opts.onend(t ? Math.max(0, t.clientX - x0) : lastDx, cancelled ? 0 : speed(), cancelled);
    }
    if (!e.touches || e.touches.length === 0) state = "idle";
  };
  const up = end(false);
  const cancel = end(true);
  root.addEventListener("touchstart", start, { passive: true, capture: true });
  root.addEventListener("touchmove", move, { passive: false, capture: true });
  root.addEventListener("touchend", up, { passive: true, capture: true });
  root.addEventListener("touchcancel", cancel, { passive: true, capture: true });
  return () => {
    root.removeEventListener("touchstart", start, { capture: true });
    root.removeEventListener("touchmove", move, { capture: true });
    root.removeEventListener("touchend", up, { capture: true });
    root.removeEventListener("touchcancel", cancel, { capture: true });
  };
}
