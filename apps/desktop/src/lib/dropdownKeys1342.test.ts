// Item 1342: the app's own dropdown — its keyboard (pure) and where its list opens (below, else above).
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { endRow, stepRow, typeAheadRow } from "./dropdownKeys";
import { placeMenu } from "./floatMenu";

const rows = [{ label: "Alpha" }, { label: "Bravo" }, { label: "Beta", disabled: true }, { label: "Bonus" }, { label: "Delta" }];

describe("1342: dropdown keys", () => {
  it("steps skip disabled rows and wrap", () => {
    expect(stepRow(rows, 1, 1)).toBe(3);
    expect(stepRow(rows, 3, -1)).toBe(1);
    expect(stepRow(rows, 4, 1)).toBe(0);
    expect(stepRow(rows, 0, -1)).toBe(4);
    expect(stepRow([{ label: "x", disabled: true }], 0, 1)).toBe(-1);
    expect(endRow(rows, 1)).toBe(0);
    expect(endRow(rows, -1)).toBe(4);
  });
  it("type-ahead: one letter cycles its rows, a word matches its start, case ignored", () => {
    expect(typeAheadRow(rows, 0, "b")).toBe(1);
    expect(typeAheadRow(rows, 1, "b")).toBe(3); // Beta disabled
    expect(typeAheadRow(rows, 3, "bb")).toBe(1); // the same letter again cycles
    expect(typeAheadRow(rows, 1, "bo")).toBe(3);
    expect(typeAheadRow(rows, 0, "DEL")).toBe(4);
    expect(typeAheadRow(rows, 0, "z")).toBe(-1);
  });
});

describe("1342: the list opens below, above when the room below is short", () => {
  const a = { top: 100, bottom: 128, left: 50, right: 200 };
  it("prefers below for a dropdown", () => {
    expect(placeMenu(a, 200, 150, 1000, 800, "left", 6, 8, "below").side).toBe("below");
  });
  it("goes above near the window's bottom", () => {
    const low = { top: 700, bottom: 728, left: 50, right: 200 };
    const p = placeMenu(low, 200, 150, 1000, 800, "left", 6, 8, "below");
    expect(p.side).toBe("above");
    expect(p.top + 150).toBeLessThanOrEqual(low.top);
  });
  it("other menus keep preferring above", () => {
    const mid = { top: 400, bottom: 428, left: 50, right: 200 };
    expect(placeMenu(mid, 200, 150, 1000, 800).side).toBe("above");
  });
});

describe("1342: no native select left on the Mac app", () => {
  it("every converted file uses the dropdown", () => {
    for (const f of ["DraftEmailCard", "CouncilPopover", "ProviderRail", "SettingsModal", "ThreadPicker", "BoxLayer"]) {
      const src = readFileSync(new URL(`./${f}.svelte`, import.meta.url), "utf8");
      expect(src, f).not.toMatch(/<select\b/);
      expect(src, f).toMatch(/<Dropdown\b/);
    }
  });
});
