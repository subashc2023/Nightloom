import { describe, expect, it } from "vitest";
import { releaseWidth, TabRelease, TAB_RELEASE_MS } from "./tabRelease";
import { TabFreeze } from "./tabFreeze";

/** A hand-driven frame clock. */
function clock() {
  let next = 1;
  const queue = new Map<number, (now: number) => void>();
  return {
    frame: (cb: (now: number) => void) => {
      const h = next++;
      queue.set(h, cb);
      return h;
    },
    cancel: (h: number) => void queue.delete(h),
    tick(now: number) {
      const due = [...queue.values()];
      queue.clear();
      for (const cb of due) cb(now);
    },
    get pending() {
      return queue.size;
    },
  };
}

describe("releaseWidth (item 1136)", () => {
  it("starts at the held width, ends at the fitted one, decelerating", () => {
    expect(releaseWidth(150, 200, 0)).toBe(150);
    expect(releaseWidth(150, 200, TAB_RELEASE_MS)).toBe(200);
    const half = releaseWidth(150, 200, TAB_RELEASE_MS / 2);
    expect(half).toBeGreaterThan(175); // ease-out: past halfway at half time
    expect(half).toBeLessThan(200);
    expect(releaseWidth(200, 150, TAB_RELEASE_MS / 2)).toBeLessThan(175); // shrinking too
  });
});

describe("TabRelease (item 1136)", () => {
  it("eases frame by frame, then hands the strip back with null", () => {
    const c = clock();
    const seen: (number | null)[] = [];
    const r = new TabRelease((w) => seen.push(w), c.frame, c.cancel);
    r.run(150, 200);
    expect(seen).toEqual([150]);
    c.tick(1000);
    c.tick(1100);
    expect(r.running).toBe(true);
    c.tick(1000 + TAB_RELEASE_MS);
    expect(seen.at(-1)).toBeNull();
    expect(r.running).toBe(false);
    const widths = seen.filter((w): w is number => w !== null);
    for (let i = 1; i < widths.length; i++) expect(widths[i]).toBeGreaterThanOrEqual(widths[i - 1]);
    expect(c.pending).toBe(0);
  });

  it("a cancel (a new close) stops it where it is, with no null", () => {
    const c = clock();
    const seen: (number | null)[] = [];
    const r = new TabRelease((w) => seen.push(w), c.frame, c.cancel);
    r.run(150, 200);
    c.tick(0);
    c.tick(50);
    r.cancel();
    c.tick(500);
    expect(seen).not.toContain(null);
    expect(r.running).toBe(false);
  });

  it("no motion (0 ms, or nothing to move) lets go at once", () => {
    const c = clock();
    const seen: (number | null)[] = [];
    new TabRelease((w) => seen.push(w), c.frame, c.cancel, 0).run(150, 200);
    new TabRelease((w) => seen.push(w), c.frame, c.cancel).run(180, 180.2);
    expect(seen).toEqual([null, null]);
    expect(c.pending).toBe(0);
  });

  it("with the hold: closes hold the width, the release starts only when the hold lets go", () => {
    const c = clock();
    const seen: (number | null)[] = [];
    const r = new TabRelease((w) => seen.push(w), c.frame, c.cancel);
    const f = new TabFreeze((w) => (w === null ? r.run(150, 190) : (r.cancel(), seen.push(w))), 2000);
    f.closed(150);
    f.closed(150);
    expect(seen).toEqual([150]);
    expect(r.running).toBe(false);
    f.thaw(); // the pointer leaves the strip
    expect(r.running).toBe(true);
    c.tick(0);
    c.tick(TAB_RELEASE_MS);
    expect(seen.at(-1)).toBeNull();
  });
});
