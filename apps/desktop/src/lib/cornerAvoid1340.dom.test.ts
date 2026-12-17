// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { settleLift, watchCornerLift } from "./cornerAvoid";

// Item 1340: the corner card bounced because every composer/streaming layout change re-measured and moved it.
describe("1340 the corner card stays put across layout changes", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => { vi.useRealTimers(); document.body.innerHTML = ""; });

  it("settleLift ignores small wobble, rises at once, falls only two whole steps", () => {
    expect(settleLift(0, 0)).toBe(0);
    const a = settleLift(0, 100);
    expect(a).toBeGreaterThanOrEqual(100);
    expect(settleLift(a, 90)).toBe(a);
    expect(settleLift(a, a - 30)).toBe(a);
    expect(settleLift(a, a + 5)).toBeGreaterThan(a);
    expect(settleLift(a, 20)).toBeLessThan(a);
    expect(settleLift(a, 0)).toBe(0);
  });

  it("repeated composer height jitter moves the card at most once", () => {
    const corner = document.createElement("div");
    const parent = document.createElement("div");
    parent.appendChild(corner);
    Object.defineProperty(corner, "offsetParent", { value: parent });
    parent.getBoundingClientRect = () => ({ left: 0, top: 0, right: 1000, bottom: 685, width: 1000, height: 685 }) as DOMRect;
    const bar = document.createElement("div");
    bar.setAttribute("data-corner-avoid", "");
    let h = 90;
    bar.getBoundingClientRect = () => ({ left: 100, right: 980, top: 685 - h, bottom: 685, width: 880, height: h }) as DOMRect;
    document.body.append(parent, bar);
    const seen: number[] = [];
    const stop = watchCornerLift(() => corner, (px) => seen.push(px));
    vi.advanceTimersByTime(200);
    for (const next of [94, 88, 95, 91, 86, 93, 90, 92]) {
      h = next;
      window.dispatchEvent(new Event("resize")); // a layout change the watcher sees
      vi.advanceTimersByTime(200);
    }
    stop();
    expect(seen.length).toBe(1);
  });
});
