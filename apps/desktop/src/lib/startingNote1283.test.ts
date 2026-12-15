import { afterEach, describe, expect, it, vi } from "vitest";

/** Item 1283 fix 5: a turn's slow start says what it waits on, in one short line, on the Mac and the phone. */
let load: number | null = 190;
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  loadAverage: vi.fn(async () => load),
}));

const { startingNote, STARTING_AFTER_MS } = await import("./startingNote");
const { machine, watchLoad } = await import("./machineLoad.svelte");

afterEach(() => vi.useRealTimers());

describe("1283 fix 5: the starting line", () => {
  const t0 = 1_000_000;
  it("nothing for a short wait, once the CLI has started, or with no start time", () => {
    expect(startingNote({ since: t0, now: t0 + STARTING_AFTER_MS - 1, started: false, load: 190 })).toBeNull();
    expect(startingNote({ since: t0, now: t0 + 70_000, started: true, load: 190 })).toBeNull();
    expect(startingNote({ since: null, now: t0 + 70_000, started: false, load: 190 })).toBeNull();
  });
  it("names the process starting, and the Mac busy when its load says so", () => {
    expect(startingNote({ since: t0, now: t0 + 70_000, started: false, load: 190.4 })).toBe("Starting Claude Code — the Mac is busy (load 190)");
    expect(startingNote({ since: t0, now: t0 + 9_000, started: false, load: 3 })).toBe("Starting Claude Code");
    expect(startingNote({ since: t0, now: t0 + 9_000, started: false, load: null })).toBe("Starting Claude Code");
  });
  it("an aside (cannot tell started) waits for it; the phone says where", () => {
    expect(startingNote({ since: t0, now: t0 + 9_000, started: null, load: 40 })).toBe("Waiting for Claude Code — the Mac is busy (load 40)");
    expect(startingNote({ since: t0, now: t0 + 9_000, started: null, load: null, on: "phone" })).toBe("Waiting for Claude Code on the Mac");
  });
  it("the clock and the load tick only while something watches", async () => {
    vi.useFakeTimers();
    const stop = watchLoad();
    await vi.advanceTimersByTimeAsync(0);
    expect(machine.load).toBe(190);
    load = 12;
    await vi.advanceTimersByTimeAsync(5_000);
    expect(machine.load).toBe(12);
    const before = machine.now;
    stop();
    stop(); // twice is once
    await vi.advanceTimersByTimeAsync(10_000);
    expect(machine.now).toBe(before);
  });
});

describe("1283 fix 5: the CLI's init line ends the starting line for its turn", () => {
  it("marks the live turn started, on screen or off", async () => {
    const { applyTurnEventTo } = await import("./state.svelte");
    const host = { state: { live: { segments: [] as never[] } as { segments: never[]; started?: boolean }, liveUsage: null }, approvals: [], chat: "c", bg: { agentInit: null } };
    applyTurnEventTo(host as never, { type: "agent_init", model: "m", tools: [], mcp_servers: [], slash_commands: [], chat: "c" } as never);
    expect(host.state.live.started).toBe(true);
  });
});
