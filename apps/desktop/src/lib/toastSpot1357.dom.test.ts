// @vitest-environment happy-dom
/*
 * Item 1357 (his words, 2026-12-18: "these notifiactions shoulb e this high bro should be at the bototm" — the
 * "Cancelled — not sent … Undo" toast at ~3/4 height, across the chat column and the Context panel). The stack's
 * place (`toastPlace` on App's `.toasts`) in a laid-out window at his sizes (1512×982, 1728×1117), with a tall
 * composer (chips) and the Context column open: (a) inside the chat column, (b) its bottom within 24 px of the
 * composer's top, (c) never over the Context column, (d) unmoved by ten page mutations, (e) above a note's Save pill
 * when the pane has no composer. The old corner lift put it at the window's right edge, lifted by the composer.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { toastPlace } from "./toastSpot";

type R = { left: number; top: number; right: number; bottom: number };
const rect = (el: Element, r: () => R) => {
  (el as HTMLElement).getBoundingClientRect = () => {
    const b = r();
    return { ...b, x: b.left, y: b.top, width: b.right - b.left, height: b.bottom - b.top, toJSON() {} } as DOMRect;
  };
};
const hit = (a: R, b: R) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;

/** The window: sidebar 260, the chat pane, the Context column 330 on the right; the stack absolute in `main`. */
function layout(W: number, H: number, opts: { composer?: boolean; saveBar?: boolean } = {}) {
  Object.defineProperty(window, "innerWidth", { value: W, configurable: true });
  Object.defineProperty(window, "innerHeight", { value: H, configurable: true });
  const main = document.createElement("div");
  const split = document.createElement("div");
  split.className = "split";
  const pane = document.createElement("section");
  pane.className = "pane";
  const rail = document.createElement("aside");
  rail.className = "rail-col";
  split.append(pane, rail);
  main.append(split);
  document.body.append(main);
  let railW = 330;
  const paneBox = () => ({ left: 260, top: 40, right: W - railW, bottom: H });
  const railBox = () => ({ left: W - railW, top: 40, right: W, bottom: H });
  rect(main, () => ({ left: 0, top: 0, right: W, bottom: H }));
  rect(pane, paneBox);
  rect(rail, railBox);
  let composerH = 300; // tall: attachment chips, a queued line, the controls row
  let composer: HTMLElement | null = null;
  if (opts.composer !== false) {
    composer = document.createElement("div");
    composer.className = "composer";
    composer.setAttribute("data-corner-avoid", "");
    pane.append(composer);
    rect(composer, () => ({ left: paneBox().left + 20, top: H - 10 - composerH, right: paneBox().right - 20, bottom: H - 10 }));
  }
  let save: HTMLElement | null = null;
  if (opts.saveBar) {
    save = document.createElement("div");
    save.className = "draftpill";
    save.setAttribute("data-corner-avoid", "");
    pane.append(save);
    rect(save, () => ({ left: paneBox().right - 260, top: H - 60, right: paneBox().right - 16, bottom: H - 16 }));
  }
  const stack = document.createElement("div");
  stack.className = "toasts";
  Object.defineProperty(stack, "offsetParent", { value: main });
  main.append(stack);
  return {
    pane, rail, composer, save, stack, paneBox, railBox,
    setComposerH: (h: number) => (composerH = h),
    setRailW: (w: number) => (railW = w),
    composerTop: () => H - 10 - composerH,
  };
}

/** The stack's box as CSS would draw it: two toasts of 34 px, 352 px wide (22rem) or the max width. */
function stackBox(stack: HTMLElement, W: number, H: number): R {
  const px = (v: string) => parseFloat(stack.style.getPropertyValue(v));
  const right = W - px("--toast-right");
  const bottom = H - px("--toast-bottom");
  const w = Math.min(352, px("--toast-maxw"));
  return { left: right - w, top: bottom - 2 * 34 - 6, right, bottom };
}

describe("1357 toasts sit at the bottom of the chat column, above the composer, never lifted", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  for (const [W, H] of [
    [1512, 982],
    [1728, 1117],
  ] as const) {
    it(`${W}×${H}: inside the column, just above a tall composer, off the Context column, still across 10 mutations`, () => {
      const L = layout(W, H);
      const act = toastPlace(L.stack);
      const at = stackBox(L.stack, W, H);
      const pane = L.paneBox();
      // (a) inside the chat column
      expect(at.left).toBeGreaterThanOrEqual(pane.left);
      expect(at.right).toBeLessThanOrEqual(pane.right);
      expect(at.top).toBeGreaterThanOrEqual(pane.top);
      // (b) its bottom within 24 px of the composer's top, not on it
      const gap = L.composerTop() - at.bottom;
      expect(gap).toBeGreaterThanOrEqual(0);
      expect(gap).toBeLessThanOrEqual(24);
      // (c) never over the Context column
      expect(hit(at, L.railBox())).toBe(false);
      // (d) ten page mutations — chips growing the composer, streaming, a bar appearing, classes — move nothing
      const before = L.stack.getAttribute("style");
      for (let i = 0; i < 10; i++) {
        L.setComposerH(300 + ((i * 37) % 120));
        const p = document.createElement("p");
        p.textContent = `streamed ${i}`;
        L.pane.append(p);
        L.pane.classList.toggle("busy");
        if (i === 4) {
          const bar = document.createElement("div");
          bar.setAttribute("data-corner-avoid", "");
          L.pane.append(bar);
        }
        vi.advanceTimersByTime(200);
        expect(L.stack.getAttribute("style")).toBe(before);
      }
      act.destroy();
      // Numbers for the report.
      console.info(`1357 ${W}x${H}: stack right ${at.right} (column right ${pane.right}, Context left ${L.railBox().left}), bottom ${at.bottom}, composer top ${L.composerTop()}, gap ${gap}`);
    });
  }

  it("the Context column closing (a window resize) re-places it at the wider column's right, same floor", () => {
    const W = 1512, H = 982;
    const L = layout(W, H);
    const act = toastPlace(L.stack);
    const a = stackBox(L.stack, W, H);
    L.setRailW(0);
    window.dispatchEvent(new Event("resize"));
    const b = stackBox(L.stack, W, H);
    expect(b.right).toBe(W - 12);
    expect(b.bottom).toBe(a.bottom);
    act.destroy();
  });

  it("a pane with no composer (a note): the stack sits just above its Save pill, not on it", () => {
    const W = 1728, H = 1117;
    const L = layout(W, H, { composer: false, saveBar: true });
    const act = toastPlace(L.stack);
    const at = stackBox(L.stack, W, H);
    const save = L.save!.getBoundingClientRect();
    expect(hit(at, save)).toBe(false);
    expect(save.top - at.bottom).toBeLessThanOrEqual(24);
    expect(hit(at, L.railBox())).toBe(false);
    act.destroy();
  });

  it("App's stack uses the place, and the corner lift is gone", () => {
    const src = readFileSync(new URL("../App.svelte", import.meta.url), "utf8");
    expect(src).toMatch(/<div class="toasts" use:toastPlace/);
    expect(src).not.toMatch(/watchCornerLift|cornerAvoid"|leftCorner\.lift/);
  });
});
