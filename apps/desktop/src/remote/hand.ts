/*
 * Item 1171 ("while my msg is sitting at the bottom the app starts fucking
 * glitching out and every time i try to scroll its fucking spasming out"):
 * scrolling the transcript is his. Every scroll the page makes on its own
 * (to the end after a send or a streamed word, a chat's pin to its end, a
 * reload's restore, an approval brought into view) asks `Hand.on` first and
 * does nothing while his finger is down, or within HAND_GRACE_MS of his last
 * touch, wheel or momentum scroll. Before this, `pinToEnd` stopped only on a
 * touchstart that came after it began (a touch already down was not seen),
 * and every stream event while near the end started a new smooth scroll to
 * the end — each one pulling the list out from under his finger.
 */

/** How long after his last touch, wheel or momentum scroll the page keeps its hands off. */
export const HAND_GRACE_MS = 900;

export class Hand {
  private down = false;
  private last = -Infinity;

  /** Whether he is scrolling (or just was): the page must not move the list. */
  on(now: number): boolean {
    return this.down || now - this.last < HAND_GRACE_MS;
  }

  touch(now: number): void {
    this.down = true;
    this.last = now;
  }
  move(now: number): void {
    this.last = now;
  }
  lift(now: number): void {
    this.down = false;
    this.last = now;
  }
  /**
   * Item 1352 issue 20: his finger left the list for a control (a tap on Send): the grace and any momentum still
   * running end here, so a scroll he asked for is never cancelled by the scroll he just made.
   */
  release(): void {
    this.down = false;
    this.last = -Infinity;
  }
  /** A scroll event: his momentum keeps the hands off while it runs; a
   *  scroll the page made when his hands were off does not count. */
  scrolled(now: number): void {
    if (this.on(now)) this.last = now;
  }

  /** Listen on the scroller; returns the un-listen. */
  attach(el: HTMLElement, clock: () => number = () => performance.now()): () => void {
    const t = () => this.touch(clock());
    const m = () => this.move(clock());
    const l = () => this.lift(clock());
    const s = () => this.scrolled(clock());
    const opts = { passive: true } as const;
    el.addEventListener("touchstart", t, opts);
    el.addEventListener("touchmove", m, opts);
    el.addEventListener("touchend", l, opts);
    el.addEventListener("touchcancel", l, opts);
    el.addEventListener("pointerdown", t, opts);
    el.addEventListener("pointerup", l, opts);
    el.addEventListener("pointercancel", l, opts);
    el.addEventListener("wheel", m, opts);
    el.addEventListener("scroll", s, opts);
    return () => {
      el.removeEventListener("touchstart", t);
      el.removeEventListener("touchmove", m);
      el.removeEventListener("touchend", l);
      el.removeEventListener("touchcancel", l);
      el.removeEventListener("pointerdown", t);
      el.removeEventListener("pointerup", l);
      el.removeEventListener("pointercancel", l);
      el.removeEventListener("wheel", m);
      el.removeEventListener("scroll", s);
    };
  }
}

/** Already at the end (within a pixel or two): a scroll to the end would only restart a smooth scroll. */
export function atEnd(el: { scrollHeight: number; scrollTop: number; clientHeight: number }): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight <= 2;
}
