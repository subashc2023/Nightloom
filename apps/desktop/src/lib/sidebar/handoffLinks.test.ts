import { describe, expect, it } from "vitest";
import { cellSize, cellsLook, cellsTip, elbowPath, linkPlan } from "./handoffLinks";

const lit = (cells: string[]) => cells.filter((c) => c !== "off").length;

describe("1051 cells", () => {
  it("50k a cell, six to the 300k line, two past it", () => {
    const l = cellsLook(0, 300_000, 1_000_000);
    expect(l.size).toBe(50_000);
    expect(l.wall).toBe(6);
    expect(l.cells).toHaveLength(8);
    expect(lit(l.cells)).toBe(0);
  });
  it("lights the cache colour, then orange for the two before the line, then red past it", () => {
    expect(cellsLook(120_000, 300_000, 1_000_000).cells).toEqual(["on", "on", "on", "off", "off", "off", "off", "off"]);
    expect(cellsLook(270_000, 300_000, 1_000_000).cells).toEqual(["on", "on", "on", "on", "near", "near", "off", "off"]);
    expect(cellsLook(330_000, 300_000, 1_000_000).cells).toEqual(["on", "on", "on", "on", "near", "near", "past", "off"]);
    expect(cellsLook(900_000, 300_000, 1_000_000).cells.slice(6)).toEqual(["past", "past"]);
  });
  it("picks the next round size when 50k would make more than eight cells to the line", () => {
    expect(cellSize(400_000)).toBe(50_000);
    expect(cellSize(450_000)).toBe(100_000);
    expect(cellSize(1_000_000)).toBe(200_000);
    expect(cellsLook(500_000, 600_000, 1_000_000)).toMatchObject({ size: 100_000, wall: 6 });
  });
  it("has no room past the line when the line is the window's end", () => {
    expect(cellsLook(100_000, 200_000, 200_000).cells).toHaveLength(4);
  });
  it("a chat never handed off: cells to the window, no wall, no warning colours", () => {
    const l = cellsLook(450_000, null, 1_000_000);
    expect(l.wall).toBeNull();
    expect(l.size).toBe(200_000);
    expect(l.cells).toEqual(["on", "on", "on", "off", "off"]);
  });
  it("tooltip: two short lines, numbers first", () => {
    expect(cellsTip(304_000, 300_000, 50_000, "Warm · 42 min left")).toBe("304k · past the 300k hand-off · 50k a cell\nWarm · 42 min left");
    expect(cellsTip(41_000, 300_000, 50_000, "Running · cache in use")).toBe("41k of 300k hand-off · 50k a cell\nRunning · cache in use");
  });
});

describe("1051 links", () => {
  const row = (id: string, parent: string | null = null) => ({ id, parent });
  it("draws an elbow when the parent is in the list, a stub when it is not", () => {
    const p = linkPlan([row("c", "b"), row("b", "a"), row("x"), row("a"), row("d", "gone")]);
    expect(p.elbows).toEqual([
      { child: "c", parent: "b", lane: 0 },
      { child: "b", parent: "a", lane: 0 },
    ]);
    expect(p.stubs).toEqual(["d"]);
  });
  it("a chain shares a lane; crossing spans take the outer lane; a third crossing becomes a stub", () => {
    // rows: 0 c1(→2), 1 c2(→3), 2 p1, 3 p2 — the spans 0–2 and 1–3 cross.
    expect(linkPlan([row("c1", "p1"), row("c2", "p2"), row("p1"), row("p2")]).elbows.map((e) => e.lane)).toEqual([0, 1]);
    const three = linkPlan([row("c1", "p1"), row("c2", "p2"), row("c3", "p3"), row("p1"), row("p2"), row("p3")]);
    expect(three.elbows).toHaveLength(2);
    expect(three.stubs).toEqual(["c3"]);
  });
  it("a parent listed above its child still links", () => {
    expect(linkPlan([row("a"), row("b", "a")]).elbows).toEqual([{ child: "b", parent: "a", lane: 0 }]);
  });
  it("the elbow rises from the parent's name line and turns into the child's", () => {
    expect(elbowPath(10, 68, 16, 24)).toBe("M10,68 L10,22 Q10,16 16,16 L24,16");
  });
});
