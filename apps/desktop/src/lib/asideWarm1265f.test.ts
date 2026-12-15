// Item 1265 follow-up (2026-12-15): a pinned aside keeps its own cache warm — its own keep-warm run, keyed apart
// from its chat, and its chip timed from its own answer carried on by its own pings.
import { describe, expect, it } from "vitest";
import { pinnedOwnCache } from "./cache";
import { asideWarmKey, touchedUntil } from "./keepWarm";
import type { KeepWarmStatus } from "./keepWarm";

const H = 3_600_000;

describe("a pinned aside's own keep-warm", () => {
  it("keys the aside's run apart from its chat, as the backend does", () => {
    expect(asideWarmKey("chat-1", "t/1 x")).toBe("chat-1__t1x");
    expect(asideWarmKey("chat-1", "a".repeat(80))).toBe(`chat-1__${"a".repeat(64)}`);
    expect(asideWarmKey("chat-1", "u-2")).not.toBe("chat-1");
  });

  it("stays warm past its answer's hour while its own pings read it, and goes cold an hour after the last", () => {
    const turns = [{ readAt: 0 }, { readAt: 10 * 60_000 }];
    // No ping: the newest answer's hour.
    expect(pinnedOwnCache(turns, 30 * 60_000, null).warm).toBe(true);
    expect(pinnedOwnCache(turns, 71 * 60_000, null).warm).toBe(false);
    // A ping at 65 min (its run's touched_ms) carries it to 125 min.
    const kw = { mode: "on", touched_ms: 65 * 60_000 } as unknown as KeepWarmStatus;
    const until = touchedUntil(kw);
    const c = pinnedOwnCache(turns, 100 * 60_000, until);
    expect(c.warm).toBe(true);
    expect(c.warmUntil).toBe(65 * 60_000 + H);
    expect(pinnedOwnCache(turns, 126 * 60_000, until).warm).toBe(false);
    // His switch off: the pings' touch no longer counts.
    const off = { mode: "off", touched_ms: 65 * 60_000 } as unknown as KeepWarmStatus;
    expect(pinnedOwnCache(turns, 100 * 60_000, touchedUntil(off)).warm).toBe(false);
  });

  it("is never shortened by an older touch", () => {
    const turns = [{ readAt: 120 * 60_000 }];
    const c = pinnedOwnCache(turns, 130 * 60_000, 30 * 60_000 + H);
    expect(c.warmUntil).toBe(120 * 60_000 + H);
  });
});
