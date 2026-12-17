/**
 * Item 1337 (his pick, "lit ground", blocker 2736): a page inside a reply is drawn as part of the reply — no frame,
 * no head bar, full height — and its buttons and the lit dot ground show while the pointer is on it. The pieces
 * here are the ones that must not depend on where the pointer is or what the page does:
 *
 * - `hoverWatch`: the hover state, keyed to the card element. WebKit tells the reply a pointer that moves into the
 *   page's sandboxed frame has *left* the card (the frame is another document), which is why, in the design round's
 *   harness, the effect "went back instantly" when he came in from the top (straight onto the page) and played
 *   when he came in from the bottom (onto the button row first). A leave whose point is still inside the card is
 *   therefore not a leave; the hover ends only when the reply sees the pointer over something outside the card, or
 *   the pointer leaves the window.
 * - `keepBelow` / `scrollerOf`: the transcript's place held when the page grows, shrinks or is hidden. The page's
 *   own area is kept out of WebKit's scroll anchoring (`overflow-anchor: none` on it), so the browser anchors on
 *   what follows the page; where scroll anchoring is missing, `keepBelow` does the same by hand.
 */

/** A point inside a box (edges included). */
export function inside(r: { left: number; right: number; top: number; bottom: number }, x: number, y: number): boolean {
  return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}

/** The element whose scroll holds `el` (the transcript, an aside's thread, the phone's chat), or null. */
export function scrollerOf(el: Element | null): HTMLElement | null {
  for (let p = el?.parentElement ?? null; p; p = p.parentElement) {
    const s = getComputedStyle(p);
    if (/(auto|scroll)/.test(s.overflowY)) return p;
  }
  return null;
}

/** Whether the browser keeps the reading place itself when content above it changes height (CSS scroll anchoring). */
export function nativeAnchoring(): boolean {
  try {
    return typeof CSS !== "undefined" && typeof CSS.supports === "function" && CSS.supports("overflow-anchor", "auto");
  } catch {
    return false;
  }
}

/**
 * How far to scroll when the card changed height by `delta` px, so that what he is reading does not move: only when
 * the card starts above the top of the view (its growth or shrink would push the lines under it); a card that starts
 * in view grows downward, as text does.
 */
export function keepBelow(cardTop: number, viewTop: number, delta: number): number {
  return cardTop < viewTop - 0.5 ? delta : 0;
}

/**
 * The card's hover, keyed to the element and never to where the pointer is on it. `set(true)` on entering (any
 * edge, any part), `set(false)` only when the pointer is seen over something outside the card or leaves the window.
 * Touch pointers never light it (the phone shows the buttons always). Returns the listeners for the card and a stop.
 */
export function hoverWatch(card: HTMLElement, set: (on: boolean) => void, win: Window = window) {
  let on = false;
  let pend: ReturnType<typeof setTimeout> | undefined;
  const turn = (next: boolean) => {
    clearTimeout(pend);
    if (next === on) return;
    on = next;
    if (on) {
      win.addEventListener("pointerover", over, true);
      win.addEventListener("pointerout", gone, true);
      win.document.documentElement.addEventListener("mouseleave", off);
      win.addEventListener("blur", off);
    } else unwatch();
    set(on);
  };
  const off = () => turn(false);
  function over(e: Event) {
    const t = e.target;
    if (t instanceof Node && card.contains(t)) return;
    turn(false);
  }
  // Out of the window altogether (nothing under the pointer); a move into the page's frame reads the same, so the
  // point decides.
  function gone(e: Event) {
    const p = e as PointerEvent;
    if (p.relatedTarget || inside(card.getBoundingClientRect(), p.clientX, p.clientY)) return;
    turn(false);
  }
  function unwatch() {
    win.removeEventListener("pointerover", over, true);
    win.removeEventListener("pointerout", gone, true);
    win.document.documentElement.removeEventListener("mouseleave", off);
    win.removeEventListener("blur", off);
    clearTimeout(pend);
  }
  const enter = (e: PointerEvent) => {
    if (e.pointerType === "touch") return;
    turn(true);
  };
  const leave = (e: PointerEvent) => {
    if (e.pointerType === "touch") return;
    // Into the page's own frame: still on the card (see the head of this file).
    if (inside(card.getBoundingClientRect(), e.clientX, e.clientY)) return;
    turn(false);
  };
  // Back from the page's frame onto the card's own parts (the button row): lit again, and a pending `left` cancelled.
  const back = (e: PointerEvent) => {
    if (e.pointerType === "touch") return;
    clearTimeout(pend);
    turn(true);
  };
  card.addEventListener("pointerenter", enter);
  card.addEventListener("pointerleave", leave);
  card.addEventListener("pointerover", back);
  return {
    /** The page's own document says the pointer left it (straight out of the window, or onto the card's row): off,
     *  unless the reply sees it over the card within a moment. */
    left() {
      if (!on) return;
      clearTimeout(pend);
      pend = setTimeout(() => turn(false), 80);
    },
    stop() {
      card.removeEventListener("pointerenter", enter);
      card.removeEventListener("pointerleave", leave);
      card.removeEventListener("pointerover", back);
      unwatch();
    },
  };
}
