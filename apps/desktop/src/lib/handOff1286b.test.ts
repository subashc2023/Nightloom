/*
 * Item 1286b, the two review nits on item 1286's hand-off (night-review-report-2026-12-15.md ## 1286):
 * one slot — two messages taken mid-flight within one flight overwrote each other's hand-off; and a Cancel or
 * Edit mid-flight left a hand-off live for a second, which a delivered bubble with the same words would replay.
 */
import { beforeEach, describe, expect, it } from "vitest";
import { FLIGHT_MS, HANDOFF_TTL_MS, forgoHandOff, noteHandOff, takeHandOff } from "./sendMotion";

const L = (x: number) => ({ channel: "queued", at: 0, x, y: 500, w: 200, h: 40 });

beforeEach(() => {
  takeHandOff("", Number.MAX_SAFE_INTEGER); // nothing left over
});

describe("1286b: hand-offs", () => {
  it("two messages taken mid-flight each keep their own flight", () => {
    noteHandOff("first", L(1), 1000, 1100);
    noteHandOff("second", L(2), 1050, 1150);
    const b = takeHandOff("second", 1200);
    const a = takeHandOff("first", 1200);
    expect(a?.launch.x).toBe(1);
    expect(a?.elapsed).toBe(200);
    expect(b?.launch.x).toBe(2);
    expect(b?.elapsed).toBe(150);
    expect(takeHandOff("first", 1210)).toBeNull(); // once
  });

  it("a Cancel or Edit before the bubble leaves: its flight is not handed on", () => {
    forgoHandOff("go on", 1000);
    noteHandOff("go on", L(1), 990, 1010);
    expect(takeHandOff("go on", 1020)).toBeNull();
  });

  it("a Cancel or Edit after the bubble left: the noted hand-off is withdrawn", () => {
    noteHandOff("go on", L(1), 990, 1010);
    forgoHandOff("go on", 1015);
    expect(takeHandOff("go on", 1020)).toBeNull();
  });

  it("a forgone message does not block a later send with the same words past the hand-off's life", () => {
    forgoHandOff("go on", 1000);
    noteHandOff("go on", L(3), 1000 + HANDOFF_TTL_MS + 10, 1000 + HANDOFF_TTL_MS + 20);
    expect(takeHandOff("go on", 1000 + HANDOFF_TTL_MS + 30)?.launch.x).toBe(3);
  });

  it("unchanged: a flight that would have landed, or stale, is not handed on", () => {
    noteHandOff("late", L(1), 0, FLIGHT_MS + 5);
    expect(takeHandOff("late", FLIGHT_MS + 10)).toBeNull();
    noteHandOff("old", L(1), 1000, 1010);
    expect(takeHandOff("old", 1010 + HANDOFF_TTL_MS + 1)).toBeNull();
  });
});
