import { describe, expect, it } from "vitest";
import { RESET_1343_KEY, resetOff1343, sharingOn } from "./sharedChanges";

function mem() {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
}

describe("1343: one-time reset of the old chat-wide off", () => {
  it("turns every chat back on once, then never again", () => {
    const st = mem();
    const prefs = { off: ["a", "b"], since: {} };
    const first = resetOff1343(prefs, st, 500)!;
    expect(first.off).toEqual([]);
    expect(sharingOn(first, "a") && sharingOn(first, "b")).toBe(true);
    expect(first.since).toEqual({ a: 500, b: 500 });
    expect(st.getItem(RESET_1343_KEY)).toBe("1");
    expect(resetOff1343({ off: ["c"], since: {} }, st, 900)).toBeNull();
  });
});
