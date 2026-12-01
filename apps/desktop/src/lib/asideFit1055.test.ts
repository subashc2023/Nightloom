import { describe, expect, it } from "vitest";
import { ASIDE_MIN, EDGES, FIT_FULL, FIT_ONE, asideFitRows, cleanSize, edgeCursor, fitSize, resizeRect } from "./asideFit";
import { loadAsides, saveAsides } from "./asides";
import type { Aside } from "./state.svelte";

/**
 * Item 1055 (his words, 2026-11-30: "I cannot expand or change the size of the aside box by dragging at the
 * corners … or like on the edges … at most, it should be one line being taken up by all those things at the
 * bottom … none, until it's like at a decent size to work"): the card resizes by every edge and corner, the size is
 * kept with the thread, and the composer's control rows follow the card's size.
 */

const start = { left: 400, top: 300, width: 440, height: 300 };
const bounds = { left: 100, top: 50, right: 1200, bottom: 800 };

describe("1055: resize by every edge and corner", () => {
  it("each edge moves only its own side", () => {
    expect(resizeRect(start, "e", 60, 99, bounds)).toEqual({ left: 400, top: 300, width: 500, height: 300 });
    expect(resizeRect(start, "s", 99, 40, bounds)).toEqual({ left: 400, top: 300, width: 440, height: 340 });
    expect(resizeRect(start, "w", -50, 99, bounds)).toEqual({ left: 350, top: 300, width: 490, height: 300 });
    expect(resizeRect(start, "n", 99, -20, bounds)).toEqual({ left: 400, top: 280, width: 440, height: 320 });
  });
  it("corners move both sides", () => {
    expect(resizeRect(start, "se", 10, 20, bounds)).toEqual({ left: 400, top: 300, width: 450, height: 320 });
    expect(resizeRect(start, "nw", -10, -20, bounds)).toEqual({ left: 390, top: 280, width: 450, height: 320 });
    expect(resizeRect(start, "ne", 10, -20, bounds)).toEqual({ left: 400, top: 280, width: 450, height: 320 });
    expect(resizeRect(start, "sw", -10, 20, bounds)).toEqual({ left: 390, top: 300, width: 450, height: 320 });
  });
  it("never under the floor, and the opposite edge stays put", () => {
    const r = resizeRect(start, "nw", 900, 900, bounds);
    expect(r.width).toBe(ASIDE_MIN.width);
    expect(r.height).toBe(ASIDE_MIN.height);
    expect(r.left + r.width).toBe(start.left + start.width);
    expect(r.top + r.height).toBe(start.top + start.height);
  });
  it("never off-screen: stops at the bounds", () => {
    const r = resizeRect(start, "se", 5000, 5000, bounds);
    expect(r.left + r.width).toBe(bounds.right);
    expect(r.top + r.height).toBe(bounds.bottom);
    const l = resizeRect(start, "nw", -5000, -5000, bounds);
    expect(l.left).toBe(bounds.left);
    expect(l.top).toBe(bounds.top);
  });
  it("every edge has a resize cursor", () => {
    expect(EDGES).toHaveLength(8);
    expect(EDGES.map(edgeCursor)).toEqual(["ns-resize", "ns-resize", "ew-resize", "ew-resize", "nesw-resize", "nwse-resize", "nwse-resize", "nesw-resize"]);
  });
});

describe("1055: the size is kept per aside", () => {
  class Mem {
    map = new Map<string, string>();
    getItem(k: string) {
      return this.map.get(k) ?? null;
    }
    setItem(k: string, v: string) {
      this.map.set(k, v);
    }
  }
  const thread = (id: number, over: Partial<Aside> = {}): Aside =>
    ({
      id,
      uid: `uid-${id}`,
      quote: null,
      draft: false,
      anchor: null,
      turns: [{ seq: id, question: "why", partial: "because", answer: "because", error: null, cancelled: false, cacheRead: 0 }],
      ...over,
    }) as Aside;

  it("written with the thread and read back the same; each aside its own", () => {
    const s = new Mem();
    saveAsides(new Map([["c1", [thread(1, { size: { width: 520, height: 410 } }), thread(2, { size: { width: 300, height: 200 } }), thread(3)]]]), s);
    const back = loadAsides(s).get("c1")!;
    expect(back[0]!.size).toEqual({ width: 520, height: 410 });
    expect(back[1]!.size).toEqual({ width: 300, height: 200 });
    expect(back[2]!.size).toBeUndefined();
  });
  it("a stored size is checked: junk dropped, under the floor raised to it", () => {
    expect(cleanSize(null)).toBeNull();
    expect(cleanSize({ width: "x", height: 3 })).toBeNull();
    expect(cleanSize({ width: -1, height: 300 })).toBeNull();
    expect(cleanSize({ width: 100, height: 50 })).toEqual(ASIDE_MIN);
  });
  it("drawn no larger than its room (a narrower window, a shorter viewport)", () => {
    expect(fitSize({ width: 700, height: 600 }, { width: 500, height: 400 })).toEqual({ width: 500, height: 400 });
    expect(fitSize({ width: 300, height: 200 }, { width: 500, height: 400 })).toEqual({ width: 300, height: 200 });
    expect(fitSize({ width: 300, height: 200 }, { width: 0, height: 0 })).toEqual({ width: 300, height: 200 });
  });
});

describe("1055: control rows by the aside's size (thresholds in asideFit.ts)", () => {
  it("large: the full box", () => {
    expect(asideFitRows({ width: 640, height: 640 })).toBe(2);
    expect(asideFitRows({ width: FIT_FULL.width, height: FIT_FULL.height })).toBe(2);
  });
  it("medium: one row (his small card, 436 × 284, and a tall narrow one)", () => {
    expect(asideFitRows({ width: 436, height: 284 })).toBe(1);
    expect(asideFitRows({ width: FIT_FULL.width - 1, height: 700 })).toBe(1);
    expect(asideFitRows({ width: 640, height: FIT_ONE.height })).toBe(1);
  });
  it("small: no row", () => {
    expect(asideFitRows({ width: 300, height: FIT_ONE.height - 1 })).toBe(0);
    expect(asideFitRows({ width: ASIDE_MIN.width, height: ASIDE_MIN.height })).toBe(0);
  });
  it("unmeasured reads as full (a test, a first paint)", () => {
    expect(asideFitRows(null)).toBe(2);
    expect(asideFitRows({ width: 0, height: 0 })).toBe(2);
  });
});
