/*
 * Item 1352 issue 12 (audit pass 2, p2-10b / p2-11): Home's Watching pick did not hold over a reload — some reloads
 * came back on Morning brief. The brief's tab is drawn from the scan, read after the tasks, so for a moment at every
 * load it is not in the row; the rules forgot its seen mark then, met it again as a new tab, put it in "ready", and
 * Follow Home moved focus to it after 10 s idle. A tab drawn late is not forgotten for being late.
 */
import { describe, expect, it } from "vitest";
import { rulesPass, type FocusBag } from "./focus";
import type { Tab } from "./tabs";

const watch: Tab = { id: "watch", view: "watch", name: "Watching", needs: 0, live: false };
const brief: Tab = { id: "brief", view: "brief", name: "Morning brief", needs: 0, live: false };
const asked = () => false;

describe("1352 (12): his Watching pick holds over a reload", () => {
  it("the brief's late tab is not new again at each load", () => {
    const fk: FocusBag = { follow: true, split: false, primed: false, ready: [], seen: {} };
    let t = 0;
    const pass = (focus: string, row: Tab[]) => rulesPass(fk, focus, null, row, { now: (t += 11_000), lastTouch: 0, busy: false }, asked, true).focus;
    // First load: the brief arrives once, is ready, and Follow takes it.
    expect(pass("watch", [watch])).toBe("watch");
    let focus = pass("watch", [watch, brief]);
    focus = pass(focus, [watch, brief]);
    expect(focus).toBe("brief");
    // He picks Watching (pickTab's effect on the bag: the brief is not waiting).
    fk.ready = fk.ready.filter((x) => x !== "watch");
    focus = "watch";
    // Three reloads: the tasks first (no brief yet), then the scan; idle each time.
    for (let i = 0; i < 3; i++) {
      focus = pass(focus, [watch]);
      focus = pass(focus, [watch, brief]);
      focus = pass(focus, [watch, brief]);
      expect(focus).toBe("watch");
      expect(fk.ready).not.toContain("brief");
    }
  });

  it("a task tab that is gone is still forgotten", () => {
    const fk: FocusBag = { follow: true, split: false, primed: true, ready: ["task:a"], seen: { "task:a": 0 } };
    rulesPass(fk, "watch", null, [watch], { now: 20_000, lastTouch: 0, busy: false }, asked, true);
    expect(fk.seen).toEqual({});
    expect(fk.ready).toEqual([]);
  });
});
