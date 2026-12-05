import { afterEach, describe, expect, it, vi } from "vitest";
import type { SessionEvent } from "./types";

/**
 * Item 1184: `settleTurnView` (the turn's-end re-read) against a slow and a
 * short read. The screen's log is never replaced by one with fewer recorded
 * entries; a short read is retried, and the first whole one is adopted.
 */
const reads: Array<() => Promise<SessionEvent[]>> = [];
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  transcript: vi.fn(() => (reads.shift() ?? (() => Promise.reject(new Error("no read"))))()),
}));

const { app } = await import("./state.svelte");
const { settleTurnView } = await import("./state/sessions.svelte");

const ev = (event: string, i: number) => ({ event, at: `t${i}` }) as unknown as SessionEvent;
const BEFORE = ["session_created", "user_message", "assistant_message", "user_message"].map(ev);
const WHOLE = [...BEFORE, ev("assistant_message", 4), ev("tool_result", 5), ev("assistant_message", 6)];

describe("1184: settleTurnView never shrinks the view", () => {
  afterEach(() => {
    vi.useRealTimers();
    reads.length = 0;
    app.busy = false;
  });

  it("a slow read: the view is what it was until the read lands, then the whole log", async () => {
    vi.useFakeTimers();
    app.activeSessionId = "c1184";
    app.parked = null;
    app.busy = false;
    app.events = WHOLE.slice(0, 4);
    reads.push(() => new Promise((r) => setTimeout(() => r(WHOLE), 300_000)));
    const done = settleTurnView(null, "c1184", null);
    await vi.advanceTimersByTimeAsync(299_000);
    expect(app.events).toHaveLength(4);
    await vi.advanceTimersByTimeAsync(1_000);
    await done;
    expect(app.events).toHaveLength(7);
  });

  it("a short read is refused and read again; the whole one is adopted", async () => {
    vi.useFakeTimers();
    app.activeSessionId = "c1184";
    app.parked = null;
    app.events = WHOLE;
    reads.push(async () => BEFORE);
    reads.push(async () => WHOLE.slice(0, 6));
    reads.push(async () => [...WHOLE, ev("title", 7)]);
    await settleTurnView(null, "c1184", null);
    expect(app.events).toHaveLength(7);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(app.events).toHaveLength(7);
    await vi.advanceTimersByTimeAsync(3_000);
    expect(app.events).toHaveLength(8);
  });

  it("a failed read keeps the view", async () => {
    app.activeSessionId = "c1184";
    app.parked = null;
    app.events = WHOLE;
    reads.push(() => Promise.reject(new Error("ipc")));
    await settleTurnView(null, "c1184", null);
    expect(app.events).toBe(WHOLE);
  });
});
