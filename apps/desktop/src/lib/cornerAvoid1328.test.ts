import { describe, expect, it } from "vitest";
import { cornerLift, CORNER_GAP } from "./cornerAvoid";

// His window ~1000x685 pt; the note editor's draft pill sits at right 1.3rem, bottom 1.2rem.
const win = { left: 0, top: 0, right: 1000, bottom: 685 };
const pill = { left: 640, top: 628, right: 978, bottom: 666 };

describe("1328 the corner stack never covers a bar", () => {
  it("lifts above the draft pill so the stack's bottom clears its top", () => {
    const lift = cornerLift(win, [pill]);
    expect(lift).toBeGreaterThan(0);
    // stack bottom edge = win.bottom - GAP - lift must be <= pill.top
    expect(win.bottom - CORNER_GAP - lift).toBeLessThanOrEqual(pill.top);
  });
  it("is 0 with no bar, or a bar left of the corner, or hidden", () => {
    expect(cornerLift(win, [])).toBe(0);
    expect(cornerLift(win, [{ left: 0, top: 628, right: 300, bottom: 666 }])).toBe(0);
    expect(cornerLift(win, [{ left: 640, top: 0, right: 640, bottom: 0 }])).toBe(0);
  });
  it("takes the highest of several bars (pill above its action row)", () => {
    const a = cornerLift(win, [pill]);
    const b = cornerLift(win, [pill, { left: 100, top: 560, right: 960, bottom: 600 }]);
    expect(b).toBeGreaterThan(a);
  });
  it("ignores a bar far up the window", () => {
    expect(cornerLift(win, [{ left: 640, top: 100, right: 978, bottom: 140 }])).toBe(0);
  });
});
