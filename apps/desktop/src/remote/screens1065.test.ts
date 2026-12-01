/**
 * Item 1065 (his round-2 picks: New chat 1, Search 2, Notifications 2): the logic behind the three screens —
 * `screens1065.ts`, which NewChatCard.svelte, NotifyDrop.svelte, HomeFirst.svelte and Remote.svelte use (item 980:
 * no source-text tests; the components' behaviour is in screens1065.dom.test.ts).
 */
import { describe, expect, it } from "vitest";
import {
  cardRows,
  churnAt,
  emptyLanes,
  invert,
  laneCount,
  modeOf,
  modePatch,
  otherWithHits,
  pruneCleared,
  pullCloses,
  pushRecentSearch,
  loadRecentSearches,
  saveRecentSearches,
  loadCleared,
  saveCleared,
  shownRows,
  swipeClears,
} from "./screens1065";
import type { Rail, SearchResult } from "./client";

const res = (matches: number): SearchResult => ({ matches, messages: 0, chats: 0, shown: 0, elapsed_ms: 1, groups: [], notes: [] });
const mem = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
};

describe("New chat 1 — the card's rows and picks", () => {
  it("draws effort and mode only where the host's rail has them", () => {
    expect(cardRows(null)).toEqual(["project", "model"]);
    expect(cardRows({ model: "opus" } as Rail)).toEqual(["project", "model"]);
    expect(cardRows({ model: "opus", effort: "high", plan: false } as Rail)).toEqual(["project", "model", "effort", "mode"]);
  });
  it("reads the mode from the rail and asks for the settings sheet's own change on a pick", () => {
    expect(modeOf(null)).toBeNull();
    expect(modeOf({ plan: true } as Rail)).toBe("Plan");
    expect(modeOf({ plan: false } as Rail)).toBe("Normal");
    expect(modePatch("Plan", { ask: false, plan: false } as Rail)).toEqual({ ask: true, plan: true });
    // Normal stops planning and leaves the approval switch as it was.
    expect(modePatch("Normal", { ask: true, plan: true } as Rail)).toEqual({ ask: true, plan: false });
    expect(modePatch("Normal", null)).toEqual({ ask: false, plan: false });
  });
  it("puts a moved node back where it was by a transform (the FLIP's invert)", () => {
    expect(invert({ left: 10, top: 200 }, { left: 10, top: 120 })).toEqual({ dx: 0, dy: 80 });
  });
});

describe("Search 2 — three lanes", () => {
  it("counts a lane once it lands, and points a no-match at another tile that has hits", () => {
    const l = emptyLanes();
    expect(laneCount(l.all)).toBeNull();
    l.all = { result: res(0), busy: false, problem: null };
    l.this = { result: res(0), busy: false, problem: null };
    expect(otherWithHits("all", l)).toBeNull();
    l.notes = { result: res(2), busy: false, problem: null };
    expect(otherWithHits("all", l)).toEqual({ scope: "notes", label: "Notes", n: 2 });
    expect(otherWithHits("notes", l)).toBeNull();
  });
  it("churns repeatable digits that differ per tile", () => {
    expect(churnAt(140, 1)).toBe(churnAt(140, 1));
    const a = [0, 70, 140, 210].map((t) => churnAt(t, 1)).join();
    const b = [0, 70, 140, 210].map((t) => churnAt(t, 2)).join();
    expect(a).not.toBe(b);
  });
  it("keeps the last five searches, newest first, once each", () => {
    let list: string[] = [];
    for (const q of ["dock", "CI red", "x", "Dock", "compact", "a1", "b2", "c3"]) list = pushRecentSearch(list, q);
    expect(list).toEqual(["c3", "b2", "a1", "compact", "Dock"]);
    const store = mem();
    saveRecentSearches(list, store);
    expect(loadRecentSearches(store)).toEqual(list);
    expect(loadRecentSearches({ getItem: () => "{oops" })).toEqual([]);
  });
});

describe("Notifications 2 — swipe to clear, pull up to close", () => {
  it("lists the rows not cleared and counts the cleared ones with the older rows", () => {
    const list = [{ key: "a" }, { key: "b" }, { key: "c" }];
    expect(shownRows(list, { b: 1 })).toEqual({ rows: [{ key: "a" }, { key: "c" }], cleared: 1 });
  });
  it("keeps a clear only while its row is still in the feed", () => {
    const m = { a: 1, gone: 1 };
    expect(pruneCleared(m, ["a", "b"])).toEqual({ a: 1 });
    const same = { a: 1 };
    expect(pruneCleared(same, ["a"])).toBe(same);
    const store = mem();
    saveCleared({ a: 1 }, store);
    expect(loadCleared(store)).toEqual({ a: 1 });
    expect(loadCleared({ getItem: () => "[1]" })).toEqual({});
  });
  it("clears past a third of the row or on a flick; closes past 90 px up or on a flick", () => {
    expect(swipeClears(-50, 360, 400)).toBe(false);
    expect(swipeClears(-130, 360, 400)).toBe(true);
    expect(swipeClears(-60, 360, 60)).toBe(true);
    expect(swipeClears(30, 360, 10)).toBe(false);
    expect(pullCloses(-60, 500)).toBe(false);
    expect(pullCloses(-100, 500)).toBe(true);
    expect(pullCloses(-40, 40)).toBe(true);
  });
});
