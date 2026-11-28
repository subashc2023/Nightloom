// Items 1034 + 1036 (2026-11-28): the row's option C marks and the threads' order, told on screen.
import { describe, expect, it } from "vitest";
import { fuelLook, fuelTip, isUnread, orderRule, ordinal, threadPlace, threadRankTip, newestByThread } from "./marks";
import { leftBehind, noteOpened } from "../leftBehind.svelte";
import { orderedThreads } from "../thread";
import type { ThreadInfo } from "../types";

const iso = (ms: number) => new Date(ms).toISOString();

describe("1034 + 2372: unread", () => {
  it("a new reply sets it; opening the chat clears it", () => {
    leftBehind.store.since = 0;
    const id = "c-unread-1";
    noteOpened(id);
    const opened = leftBehind.store.marks[id]!.opened!;
    const reply = iso(opened + 60_000);
    expect(isUnread(iso(opened - 60_000), opened, 0, false)).toBe(false);
    expect(isUnread(reply, leftBehind.store.marks[id]!.opened, 0, false)).toBe(true);
    // Open it (the transcript writes `opened` now, later than the reply).
    leftBehind.store.marks[id]!.opened = opened + 120_000;
    expect(isUnread(reply, leftBehind.store.marks[id]!.opened, 0, false)).toBe(false);
  });
  it("never the chat in front, never a running one, never a reply older than the marks", () => {
    const r = iso(10_000);
    expect(isUnread(r, 0, 0, true)).toBe(false);
    expect(isUnread(r, 0, 0, false, true)).toBe(false);
    expect(isUnread(r, 0, 20_000, false)).toBe(false);
    expect(isUnread(undefined, 0, 0, false)).toBe(false);
  });
});

describe("1034 (option C): the fuel line", () => {
  it("colour per cache state: lit amber warm, dimming as it drains; grey cold; blue only while running", () => {
    const fresh = fuelLook(0.2, 0.3, "warm", 1, false);
    const drained = fuelLook(0.2, 0.3, "warm", 0, false);
    expect(fresh.state).toBe("warm");
    expect(fresh.color).toContain("var(--accent) 100%");
    expect(drained.color).toContain("var(--accent) 45%");
    expect(fresh.lit).toBe(true);
    expect(fuelLook(0.2, 0.3, "kept", 0.1, false).color).toContain("var(--accent) 100%");
    const cold = fuelLook(0.2, 0.3, "cold", 0, false);
    expect(cold.state).toBe("cold");
    expect(cold.color).not.toContain("--accent");
    expect(cold.color).not.toContain("--signal");
    expect(cold.lit).toBe(false);
    expect(fuelLook(0.2, 0.3, null, 0, false).state).toBe("cold");
    for (const face of ["warm", "kept", "cold", null] as const) {
      const l = fuelLook(0.2, 0.3, face, 0.5, true);
      expect([l.state, l.color]).toEqual(["live", "var(--signal)"]);
    }
    for (const face of ["warm", "kept", "cold", null] as const) expect(fuelLook(0.2, 0.3, face, 0.5, false).color).not.toContain("--signal");
  });
  it("length is how full: the tick at 60% for a 30% mark, orange past it", () => {
    const under = fuelLook(0.18, 0.3, "warm", 1, false);
    expect(under.tick).toBe(60);
    expect(under.base).toBe(36);
    expect(under.over).toBe(0);
    const past = fuelLook(0.41, 0.3, "cold", 0, false);
    expect(past.base).toBe(60);
    expect(past.over).toBe(22);
    expect(fuelLook(0.5, 1, "cold", 0, false).tick).toBeNull();
    expect(fuelLook(null, 0.3, "warm", 1, false)).toMatchObject({ base: 4, tick: null });
  });
  it("its hover is two short lines, numbers first", () => {
    expect(fuelTip(180_000, 300_000, false, "Warm · 42 min left", false)).toBe("180k of 300k hand-off\nWarm · 42 min left");
    expect(fuelTip(410_000, 300_000, true, null, false)).toBe("410k · past the 300k hand-off\nNo cache yet");
    expect(fuelTip(220_000, 300_000, false, "Cold since 9:40 AM", true).split("\n")).toHaveLength(2);
  });
});

const T = (slug: string, touched: string | null = null): ThreadInfo => ({ slug, title: slug, status: "", touched, start_here_words: 0, tokens: 0, flags: 0 });

describe("1036: the order rule, told on screen", () => {
  it("names his order (with the new ones on top) or recency before his first drag", () => {
    expect(orderRule(true, 1)).toBe("your order · 1 new on top");
    expect(orderRule(true, 0)).toBe("your order");
    expect(orderRule(false, 0)).toBe("most recent first · drag one to set your order");
    expect(threadPlace("a", ["a", "b"])).toBe("yours");
    expect(threadPlace("c", ["a", "b"])).toBe("new");
    expect(threadPlace("a", undefined)).toBe("recent");
    expect(threadRankTip(1, 8, "yours")).toBe("2nd of 8 · placed by you\nDrag ⋮⋮ to move it");
    expect([ordinal(1), ordinal(3), ordinal(11), ordinal(22)]).toEqual(["1st", "3rd", "11th", "22nd"]);
  });
});

describe("1036 + blocker 2375: threads he has not placed sort by his newest chat", () => {
  const day = (d: string) => Date.parse(`${d}T00:00:00`);
  // The backend's order: thread.md's change day (thread.rs list_threads).
  const backend = [T("old-md-busy", "2026-11-01"), T("fresh-md", "2026-11-20"), T("stale", "2026-10-01")].sort((a, b) =>
    (b.touched ?? "").localeCompare(a.touched ?? ""),
  );
  const sessions = [
    { thread: "old-md-busy", modified: iso(day("2026-11-28") + 9 * 3600_000) },
    { thread: "fresh-md", modified: iso(day("2026-11-21")) },
    { thread: "old-md-busy", modified: iso(day("2026-11-02")) },
    { modified: iso(day("2026-11-28")) },
  ];
  it("before his first drag: a thread he chats in daily stays on top though its thread.md is old", () => {
    const newest = newestByThread(sessions);
    expect(orderedThreads(backend, undefined, newest).map((t) => t.slug)).toEqual(["old-md-busy", "fresh-md", "stale"]);
  });
  it("after his drag: his order stands, the new ones on top by their newest chat", () => {
    const newest = newestByThread(sessions);
    expect(orderedThreads(backend, ["stale"], newest).map((t) => t.slug)).toEqual(["old-md-busy", "fresh-md", "stale"]);
    expect(orderedThreads(backend, ["old-md-busy", "stale"], newest).map((t) => t.slug)).toEqual(["fresh-md", "old-md-busy", "stale"]);
  });
  it("a thread just made (no chat yet) counts its thread.md day", () => {
    const newest = newestByThread(sessions);
    const made = T("just-made", "2026-11-29");
    expect(orderedThreads([...backend, made], undefined, newest)[0]!.slug).toBe("just-made");
  });
});
