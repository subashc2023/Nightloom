import { afterEach, describe, expect, it, vi } from "vitest";
import type { SessionEvent } from "./types";

/**
 * Item 1282 (2026-12-14, load ~200): the turn's-end read was refused — `transcript` answers "the chat is running a
 * turn" while the log's lock is held — and `settleTurnView` kept the view and never asked again, so the turn's record
 * never reached the screen (the tab's timing log said 54 entries at 10:41 and 10:43 PM; the log held 59). Here the read
 * is refused, slow, and refused again while his next turn runs, with artificial delays.
 */
const RUNNING = "the chat is running a turn — the transcript is what is on screen, and it refreshes when the turn ends";
const reads: Array<() => Promise<SessionEvent[]>> = [];
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  transcript: vi.fn(() => (reads.shift() ?? (() => Promise.reject(new Error(RUNNING))))()),
}));

const { app } = await import("./state.svelte");
const { settleTurnView, recordPending, forgetUnlanded } = await import("./state/sessions.svelte");
const { ghostLanded } = await import("./turnEndView");

const ev = (event: string, i: number) => ({ event, at: `t${i}` }) as unknown as SessionEvent;
const BEFORE = ["session_created", "user_message", "assistant_message", "user_message"].map(ev);
// The stopped reply, his mid-reply message, its answer.
const WHOLE = [...BEFORE, ev("assistant_message", 4), ev("tool_result", 5), ev("user_message", 6), ev("assistant_message", 7)];
const refused = () => Promise.reject(new Error(RUNNING));
const CHAT = "c1282";

function onScreen(events: SessionEvent[]): void {
  app.activeSessionId = CHAT;
  app.parked = null;
  app.busy = false;
  app.events = events;
}

describe("1282: a refused or slow turn's-end read is asked again until the record lands", () => {
  afterEach(() => {
    vi.useRealTimers();
    reads.length = 0;
    app.busy = false;
    forgetUnlanded();
  });

  it("refused at the turn's end (lock held a moment): read again and adopted", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    reads.push(refused, refused, async () => WHOLE);
    await settleTurnView(null, CHAT, null);
    expect(app.events).toBe(BEFORE);
    expect(recordPending(CHAT)).toBe(true);
    await vi.advanceTimersByTimeAsync(500);
    expect(app.events).toBe(BEFORE);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(app.events).toBe(WHOLE);
    expect(recordPending(CHAT)).toBe(false);
  });

  it("refused for minutes (load): still asked, and adopted when it lands", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    for (let i = 0; i < 12; i++) reads.push(refused);
    reads.push(() => new Promise((r) => setTimeout(() => r(WHOLE), 60_000)));
    await settleTurnView(null, CHAT, null);
    await vi.advanceTimersByTimeAsync(5 * 60_000);
    expect(app.events).toBe(WHOLE);
  });

  it("his next turn running meanwhile pauses it; that turn's own end lands the whole log", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    reads.push(refused);
    await settleTurnView(null, CHAT, null);
    // He sends: his message drawn, the new turn runs (its lock refuses every read).
    const mine = ev("user_message", 8);
    app.events = [...BEFORE, mine];
    app.busy = true;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(app.events).toEqual([...BEFORE, mine]);
    // The new turn ends; its read lands with both turns.
    app.busy = false;
    const all = [...WHOLE, mine, ev("assistant_message", 9)];
    reads.length = 0;
    reads.push(async () => all);
    await settleTurnView(null, CHAT, null);
    expect(app.events).toBe(all);
    expect(recordPending(CHAT)).toBe(false);
    // The older loop is over: nothing replaces the view again.
    reads.push(async () => BEFORE);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(app.events).toBe(all);
  });

  it("another chat opened during the wait ends the loop; that chat's view is its own", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    reads.push(refused);
    await settleTurnView(null, CHAT, null);
    app.activeSessionId = "other";
    const other = [ev("session_created", 0)];
    app.events = other;
    reads.push(async () => WHOLE);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(app.events).toBe(other);
    expect(recordPending(CHAT)).toBe(false);
  });

  it("his next message drawn past the ghost's base is not its record", () => {
    expect(ghostLanded([...BEFORE, ev("user_message", 4)], 4)).toBe(false);
    expect(ghostLanded(WHOLE, 4)).toBe(true);
  });
});
