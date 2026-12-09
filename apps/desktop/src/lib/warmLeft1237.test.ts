import { describe, expect, it } from "vitest";
import type { KeepWarmStatus } from "./keepWarm";
import { CARD_OPEN_MS } from "./leftBehind";
import { WARM_AWAY_MS, WARM_REASK_UNKNOWN_MS, prunedAsked, warmPick, warmStands, warmWhy } from "./warmLeft";

const NOW = 1_800_000_000_000;
const MIN = 60_000;

function st(chat: string, over: Partial<KeepWarmStatus> = {}): KeepWarmStatus {
  return {
    chat,
    mode: "on",
    scheduled: true,
    warm_until_ms: NOW + 60 * MIN,
    touched_ms: null,
    next_ping_ms: NOW + 20 * MIN,
    why: null,
    spent: { pings: 0, cache_read: 0, cache_write: 0, output: 0, cost_usd: 0 },
    policy: { every_ms: 55 * MIN, cap_ms: 6 * 60 * MIN, min_context: 0 },
    ...over,
  };
}
const left = (m: Record<string, number>) => (c: string) => m[c] ?? 0;
const none = new Set<string>();

describe("item 1237: the kept-warm card", () => {
  it("a chat with no read mark, once answered, is asked again after a day, not never (merge9 review)", () => {
    const by = { a: st("a") };
    expect(warmPick(by, NOW, none, left({}), { a: NOW - 60 * MIN })).toBeNull();
    expect(warmPick(by, NOW, none, left({}), { a: NOW - WARM_REASK_UNKNOWN_MS })?.chat).toBe("a");
  });
  it("asks about a kept-warm chat he left 15 min ago, not one left 5 min ago", () => {
    const by = { a: st("a"), b: st("b") };
    expect(warmPick(by, NOW, none, left({ a: NOW - 5 * MIN, b: NOW - WARM_AWAY_MS }), {})?.chat).toBe("b");
    expect(warmPick(by, NOW, none, left({ a: NOW - 5 * MIN, b: NOW - 5 * MIN }), {})).toBeNull();
  });
  it("never a chat in front or running, a switch off, a run without pings, or a cold one", () => {
    const by = {
      a: st("a"),
      b: st("b", { mode: "off" }),
      c: st("c", { scheduled: false, why: "cap" }),
      d: st("d", { warm_until_ms: NOW - 1 }),
    };
    expect(warmPick(by, NOW, new Set(["a"]), left({}), {})).toBeNull();
  });
  it("the soonest to go cold first", () => {
    const by = { a: st("a", { warm_until_ms: NOW + 50 * MIN }), b: st("b", { warm_until_ms: NOW + 10 * MIN }) };
    expect(warmPick(by, NOW, none, left({}), {})?.chat).toBe("b");
  });
  it("an answer holds until he has been back in the chat", () => {
    const by = { a: st("a") };
    const leftAt = NOW - 30 * MIN;
    expect(warmPick(by, NOW, none, left({ a: leftAt }), { a: NOW - 10 * MIN })).toBeNull();
    // Back in it after the answer, then away 15 min again: asked again.
    expect(warmPick(by, NOW, none, left({ a: NOW - 16 * MIN }), { a: NOW - 20 * MIN })?.chat).toBe("a");
  });
  it("an open card stands while the cache is warm, pings or not; goes cold, in front, or running and it goes", () => {
    expect(warmStands(st("a"), NOW, none)).toBe(true);
    expect(warmStands(st("a", { scheduled: false, why: "sleep" }), NOW, none)).toBe(true);
    expect(warmStands(st("a", { warm_until_ms: NOW - 1 }), NOW, none)).toBe(false);
    expect(warmStands(st("a"), NOW, new Set(["a"]))).toBe(false);
    expect(warmStands(st("a", { mode: "off", scheduled: false, why: "off" }), NOW, none)).toBe(false);
    expect(warmStands(undefined, NOW, none)).toBe(false);
  });
  it("its line: until when, and what the pings cost", () => {
    const clock = () => "3:40 AM";
    expect(warmWhy(st("a"), NOW, clock)).toBe("Cache kept warm until 3:40 AM");
    expect(warmWhy(st("a", { spent: { pings: 2, cache_read: 0, cache_write: 0, output: 0, cost_usd: 0.12 } }), NOW, clock)).toBe(
      "Cache kept warm until 3:40 AM · 2 pings ≈ $0.12",
    );
    expect(warmWhy(st("a", { scheduled: false, why: "cap" }), NOW, clock)).toBe("Warm until 3:40 AM, no more pings");
  });
  it("old answers are pruned after a week", () => {
    expect(prunedAsked({ a: NOW - 8 * 86_400_000, b: NOW - MIN }, NOW)).toEqual({ b: NOW - MIN });
  });
  it("the daily card stays 8 s (the toasts' floor), not 4 s", () => {
    expect(CARD_OPEN_MS).toBe(8_000);
  });
});
