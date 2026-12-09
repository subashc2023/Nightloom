import { describe, expect, it, vi } from "vitest";
import { BROWSER_ON_1238_KEY, browserOnOnce } from "./browserDefault1238";

function store(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
  };
}

describe("browserOnOnce (item 1238)", () => {
  it("turns the old default's off on, once, and saves", () => {
    const s = store();
    const draft = { agentChrome: false };
    const save = vi.fn();
    expect(browserOnOnce(draft, s, save)).toBe(true);
    expect(draft.agentChrome).toBe(true);
    expect(save).toHaveBeenCalledTimes(1);
    expect(s.getItem(BROWSER_ON_1238_KEY)).not.toBeNull();
    // He turns it off afterwards: it stays off.
    draft.agentChrome = false;
    expect(browserOnOnce(draft, s, save)).toBe(false);
    expect(draft.agentChrome).toBe(false);
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("leaves an on switch alone and saves nothing", () => {
    const draft = { agentChrome: true };
    const save = vi.fn();
    expect(browserOnOnce(draft, store(), save)).toBe(true);
    expect(draft.agentChrome).toBe(true);
    expect(save).not.toHaveBeenCalled();
  });

  it("does nothing without storage", () => {
    const draft = { agentChrome: false };
    const broken = {
      getItem: () => {
        throw new Error("no storage");
      },
      setItem: () => {},
    };
    expect(browserOnOnce(draft, broken, vi.fn())).toBe(false);
    expect(draft.agentChrome).toBe(false);
  });
});
