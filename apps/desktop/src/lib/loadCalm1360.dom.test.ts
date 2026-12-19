// @vitest-environment happy-dom
/*
 * Item 1360: under a load of ~340 WebKit killed the page's GPU process as unresponsive and the window went black for
 * 2 min 47 s. These simulate the slow condition — a load reading far past the cores, and a page tick that comes late —
 * and check the page stops its endless loops and logs the stall. Before 1360 there was no calm and no stall line.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const logged: string[] = [];
let load: number | null = 1;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args?: { text?: string }) => {
    if (cmd === "frontend_error_log" && args?.text) logged.push(args.text);
    if (cmd === "load_average") return load;
    return null;
  },
}));

const calm = await import("./loadCalm");

describe("calmStep (1360)", () => {
  const off = { calm: false, quietSince: null };
  it("enters at 3x the cores and not below", () => {
    expect(calm.calmStep(off, 23.9, 8, 0).calm).toBe(false);
    expect(calm.calmStep(off, 24, 8, 0).calm).toBe(true);
  });
  it("leaves only after 30 s under 2x the cores", () => {
    let s = calm.calmStep(off, 340, 8, 0);
    s = calm.calmStep(s, 15, 8, 1_000);
    expect(s.calm).toBe(true);
    s = calm.calmStep(s, 20, 8, 20_000); // back over 2x: the quiet clock restarts
    s = calm.calmStep(s, 10, 8, 25_000);
    s = calm.calmStep(s, 10, 8, 50_000);
    expect(s.calm).toBe(true);
    s = calm.calmStep(s, 10, 8, 55_000);
    expect(s.calm).toBe(false);
  });
  it("ignores a missing reading", () => {
    expect(calm.calmStep(off, null, 8, 0)).toBe(off);
  });
});

describe("stallOf (1360)", () => {
  it("only a tick more than 2.5 s late counts", () => {
    expect(calm.stallOf(0, 1_000)).toBeNull();
    expect(calm.stallOf(0, 3_400)).toBeNull();
    expect(calm.stallOf(0, 5_000)).toBe(4_000);
  });
});

function fakeAnim(iterations: number) {
  const a = {
    playState: "running" as AnimationPlayState,
    effect: { getTiming: () => ({ iterations }) },
    pause: vi.fn(() => (a.playState = "paused")),
    play: vi.fn(() => (a.playState = "running")),
  };
  return a;
}

describe("installLoadCalm under a slow, overloaded Mac (1360)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(0);
    logged.length = 0;
  });
  afterEach(() => vi.useRealTimers());

  it("pauses endless loops at high load, logs a late tick, and resumes after the load settles", async () => {
    const loop = fakeAnim(Infinity);
    const once = fakeAnim(1);
    (document as unknown as { getAnimations: () => unknown[] }).getAnimations = () => [loop, once];
    Object.defineProperty(navigator, "hardwareConcurrency", { value: 8, configurable: true });
    load = 340;
    calm.installLoadCalm();
    await vi.advanceTimersByTimeAsync(1_000); // first tick reads the load
    expect(calm.calmNow()).toBe(true);
    expect(document.documentElement.classList.contains("nl-calm")).toBe(true);
    expect(loop.pause).toHaveBeenCalled();
    expect(once.pause).not.toHaveBeenCalled();
    expect(logged.some((l) => l.startsWith("calm: on at load 340"))).toBe(true);

    // A starved main thread: the clock jumps 6 s between two ticks.
    vi.setSystemTime(Date.now() + 5_000);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(logged.some((l) => /^stall: page tick 5\.0 s late, load 340/.test(l))).toBe(true);

    load = 4;
    await vi.advanceTimersByTimeAsync(40_000);
    expect(calm.calmNow()).toBe(false);
    expect(document.documentElement.classList.contains("nl-calm")).toBe(false);
    expect(loop.play).toHaveBeenCalled();
    expect(logged.some((l) => l.startsWith("calm: off"))).toBe(true);
  });
});
