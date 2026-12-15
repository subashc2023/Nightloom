import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PUT_BACK_MS, holdScroll, holdWhileDrawing, leaveScroll, recallScroll, rememberScroll, resetScroll } from "./scroll.svelte";
import { nearestDelta, settledTop, type BlockEl, type Hold } from "./readingPlace";

/**
 * Item 1269: the chat's place across an aside's tab put in front of it and taken away, N times. The transcript is
 * unmounted and mounted again each time; WebKit anchors scrolling, so a block above his line that draws after the
 * view is put back (a picture, a diagram) moves `scrollTop` down by its height, and the scroll event records it.
 * Measured in the real App (notes/runner-design/1269-harness): with only a raw `top` kept, 81 px lower per trip
 * for an 81 px block. This models that page — paragraphs of known height, one drawn late, the anchoring — and runs
 * the store's half of the fix: the lines in view kept on the entry (`holdScroll`), held on return (`settledTop`).
 */
const KEY = "poc7";
const VIEW = 600;

/** A column of paragraphs; `late` is the one drawn after the mount, `grow` px added to paragraph 1. */
function page(late: number, grow = 0) {
  const heights = Array.from({ length: 40 }, (_, i) => 80 + (i % 5) * 13 + (i === 1 ? grow : 0));
  let lateDrawn = false;
  let scrollTop = 0;
  const h = (i: number) => (i === late && !lateDrawn ? 0 : heights[i]);
  const topOf = (i: number) => {
    let y = 0;
    for (let k = 0; k < i; k++) y += h(k);
    return y;
  };
  const els = (): BlockEl[] =>
    heights.map((_, i) => ({
      tagName: "P",
      textContent: `paragraph ${i}`,
      closest: () => null,
      getBoundingClientRect: () => ({ top: topOf(i) - scrollTop, bottom: topOf(i) + h(i) - scrollTop, height: h(i) }),
    }));
  return {
    get top() {
      return scrollTop;
    },
    set top(v: number) {
      scrollTop = Math.max(0, v);
    },
    /** Where paragraph `i` sits against the view's top edge. */
    at: (i: number) => topOf(i) - scrollTop,
    /** The late block draws; WebKit's scroll anchoring keeps the text in view where it was. */
    drawLate() {
      if (lateDrawn) return;
      const before = topOf(late + 1);
      lateDrawn = true;
      scrollTop += topOf(late + 1) - before;
    },
    /** The lines in view, as `readingPlace` reads them (view-relative tops). */
    holds: (): Hold[] =>
      els()
        .filter((e) => e.getBoundingClientRect().bottom > 0 && e.getBoundingClientRect().top < VIEW)
        .slice(0, 4)
        .map((e) => ({ tag: e.tagName, text: e.textContent ?? "", top: e.getBoundingClientRect().top })),
    els,
  };
}

/** One mount: what the transcript does with the entry, then the late block draws, then it settles. */
function mountAndSettle(p: ReturnType<typeof page>, keepLines: boolean): void {
  const entry = recallScroll(KEY)!;
  p.top = entry.top;
  if (entry.holds?.length) {
    // `holdPlace`, then again on every size change while it draws (`holdReturnPlace`).
    const hold = () => {
      const to = settledTop(entry.holds!, entry.top, p.top, (h) => nearestDelta(h, p.els()));
      if (to !== null) p.top = to;
    };
    hold();
    p.drawLate();
    hold();
  } else p.drawLate();
  // The anchoring's scroll event, recorded as the view scrolls (holds dropped, as `rememberScroll` does).
  rememberScroll(KEY, p.top, false, 0);
  if (keepLines) holdScroll(KEY, p.top, p.holds(), 0);
}

function roundTrips(n: number, keepLines: boolean, growAt = -1): number[] {
  resetScroll();
  const reading = 12;
  let p = page(3);
  p.drawLate();
  p.top = p.at(reading) - 200; // he reads paragraph 12, 200 px under the view's top
  rememberScroll(KEY, p.top, false, 0);
  if (keepLines) holdScroll(KEY, p.top, p.holds(), 0);
  const want = p.at(reading);
  const drift: number[] = [];
  for (let i = 1; i <= n; i++) {
    // Unmounted (the aside's tab in front): the DOM is gone before the teardown, so the entry is what is left.
    const last = recallScroll(KEY)!;
    leaveScroll(KEY, last.top, last.from, last.holds);
    p = page(3, i >= growAt && growAt >= 0 ? 120 : 0);
    mountAndSettle(p, keepLines);
    drift.push(p.at(reading) - want);
  }
  return drift;
}

describe("the chat's place across an aside's tab and back (item 1269)", () => {
  beforeEach(() => resetScroll());

  it("a raw top walks down by the late block's height every trip (the bug, as measured)", () => {
    const drift = roundTrips(10, false);
    expect(drift[0]).toBeLessThan(-1);
    expect(drift[9]).toBeLessThan(drift[0] * 5);
  });

  it("with the lines kept, 10 round trips land within a pixel of where he was", () => {
    for (const d of roundTrips(10, true)) expect(Math.abs(d)).toBeLessThanOrEqual(1);
  });

  it("and still when content above his line grows between trips", () => {
    for (const d of roundTrips(12, true, 4)) expect(Math.abs(d)).toBeLessThanOrEqual(1);
  });

  it("holdScroll keeps nothing for a chat held at its foot, or with no lines", () => {
    rememberScroll(KEY, 500, true);
    holdScroll(KEY, 400, [{ tag: "P", text: "x", top: 10 }]);
    expect(recallScroll(KEY)).toEqual({ top: 500, pinned: true });
    rememberScroll(KEY, 500, false, 3);
    holdScroll(KEY, 480, []);
    expect(recallScroll(KEY)?.holds).toBeUndefined();
    holdScroll(KEY, 480, [{ tag: "P", text: "x", top: 10 }]);
    expect(recallScroll(KEY)).toEqual({ top: 480, pinned: false, from: 3, holds: [{ tag: "P", text: "x", top: 10 }] });
  });
});

describe("holdWhileDrawing's end (item 1269)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("window", { addEventListener: () => {}, removeEventListener: () => {} });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  const view = () => ({ children: [], addEventListener: () => {}, removeEventListener: () => {} }) as unknown as HTMLElement;

  it("tells its caller once, when the span ends or when it is stopped", () => {
    const end = vi.fn();
    holdWhileDrawing(view(), () => {}, PUT_BACK_MS, end);
    vi.advanceTimersByTime(PUT_BACK_MS + 10);
    expect(end).toHaveBeenCalledTimes(1);
    const end2 = vi.fn();
    const stop = holdWhileDrawing(view(), () => {}, PUT_BACK_MS, end2);
    stop();
    stop();
    vi.advanceTimersByTime(PUT_BACK_MS + 10);
    expect(end2).toHaveBeenCalledTimes(1);
  });
});
