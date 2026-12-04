// Item 1121 wave 2: the ChatGPT plan's gauges — each window named by its own length, the limit-hit side case.
import { describe, expect, it } from "vitest";
import { codexChip, codexRailRows, shortLabel, tightest } from "./codexPlan";
import type { CodexPlan } from "./api";

const NOW = Date.parse("2026-12-04T09:00:00Z");
// The free plan as read live 2026-12-04 1:14 AM: one 30-day window.
const free: CodexPlan = {
  windows: [{ label: "30 days", minutes: 43200, used_percent: 1, resets_at: "2027-01-03T00:00:00Z" }],
  plan: "free",
  limit_reached: false,
  sampled_at_ms: NOW,
};
const two: CodexPlan = {
  windows: [
    { label: "5 hours", minutes: 300, used_percent: 30, resets_at: null },
    { label: "week", minutes: 10080, used_percent: 70, resets_at: null },
  ],
  plan: "plus",
  limit_reached: false,
  sampled_at_ms: NOW,
};

describe("ChatGPT plan gauges", () => {
  it("short marks by length", () => {
    expect(shortLabel({ label: "30 days", minutes: 43200 })).toBe("30d");
    expect(shortLabel({ label: "week", minutes: 10080 })).toBe("wk");
    expect(shortLabel({ label: "5 hours", minutes: 300 })).toBe("5h");
    expect(shortLabel({ label: "window", minutes: null })).toBe("window");
  });

  it("the free plan's one window: the chip says 1% of 30 days, the tip names the plan", () => {
    const c = codexChip(free, NOW)!;
    expect(c.figure).toBe("1%");
    expect(c.mark).toBe("30d");
    expect(c.limit).toBe(false);
    expect(c.tip.split("\n")).toHaveLength(2);
    expect(c.tip).toContain("ChatGPT 30 days 1%");
    expect(c.tip).toContain("free plan");
    expect(codexRailRows(free, NOW).map((r) => [r.name, r.percent])).toEqual([["30 days", 1]]);
  });

  it("two windows: the chip shows the fuller, the tip the other", () => {
    expect(tightest(two)?.label).toBe("week");
    const c = codexChip(two, NOW)!;
    expect(c.figure).toBe("70%");
    expect(c.mark).toBe("wk");
    expect(c.tip).toContain("5 hours 30%");
    expect(codexRailRows(two, NOW).map((r) => r.name)).toEqual(["5 hours", "Week"]);
  });

  it("limit hit: the chip reads limit, full dial, and the tip says when it resets", () => {
    const hit: CodexPlan = { ...free, windows: [{ ...free.windows[0], used_percent: 100 }], limit_reached: true };
    const c = codexChip(hit, NOW)!;
    expect(c.figure).toBe("limit");
    expect(c.share).toBe(1);
    expect(c.tip.startsWith("ChatGPT limit reached · resets")).toBe(true);
    expect(codexRailRows(hit, NOW)[0].full).toBe(true);
  });

  it("no reading or no window: nothing drawn", () => {
    expect(codexChip(null)).toBeNull();
    expect(codexChip({ ...free, windows: [] })).toBeNull();
    expect(codexRailRows(null)).toEqual([]);
  });
});
