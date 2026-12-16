// Item 1324 (his 2026-12-16: "i havent used this chat in like 2 weeks"): a Dec 2 compaction's divider read
// "9:29 AM" on Dec 16 and looked like that morning's. A divider not from today carries its day.
import { describe, expect, it } from "vitest";
import { dayClock, handOffLine } from "./home";

const dec2 = new Date(2026, 11, 2, 9, 29).toISOString();
const dec16 = new Date(2026, 11, 16, 13, 45);

describe("1324: a divider not from today says its day", () => {
  it("today: the clock alone", () => {
    expect(dayClock(new Date(2026, 11, 16, 9, 29).toISOString(), dec16)).toBe("9:29 AM");
  });
  it("another day this year: the clock and the day", () => {
    expect(dayClock(dec2, dec16)).toBe("9:29 AM, Dec 2");
    expect(handOffLine({ context: 299_139, at: dec2, reason: "compact", trigger: "auto-cold" }, dec16)).toBe(
      "Compacted automatically while idle · 299k → summary · 9:29 AM, Dec 2",
    );
  });
  it("another year: the year too", () => {
    expect(dayClock(new Date(2025, 11, 2, 9, 29).toISOString(), dec16)).toBe("9:29 AM, Dec 2 2025");
  });
});
