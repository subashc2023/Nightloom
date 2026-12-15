import { afterEach, describe, expect, it, vi } from "vitest";
import type { SessionEvent } from "./types";

/**
 * Item 1283 (Nightloom under load), fix 3: a switch to the open chat's tab re-reads a view whose turn's record has
 * not landed (its turn's-end read was refused or short). Reads are scripted (refused, short, whole).
 */
const RUNNING = "the chat is running a turn — the transcript is what is on screen, and it refreshes when the turn ends";
const reads: Array<() => Promise<SessionEvent[]>> = [];
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  transcript: vi.fn(() => (reads.shift() ?? (() => Promise.reject(new Error(RUNNING))))()),
}));

const { app } = await import("./state.svelte");
const { settleTurnView, recordPending, forgetUnlanded } = await import("./state/sessions.svelte");
const { showContentOf } = await import("./state/tabs.svelte");

const ev = (event: string, i: number) => ({ event, at: `t${i}` }) as unknown as SessionEvent;
const BEFORE = ["session_created", "user_message", "assistant_message"].map(ev);
const WHOLE = [...BEFORE, ev("user_message", 3), ev("assistant_message", 4)];
const refused = () => Promise.reject(new Error(RUNNING));
const CHAT = "c1283";

function onScreen(events: SessionEvent[]): void {
  app.activeSessionId = CHAT;
  app.parked = null;
  app.busy = false;
  app.view = "chat";
  app.events = events;
}

afterEach(() => {
  vi.useRealTimers();
  reads.length = 0;
  app.busy = false;
  forgetUnlanded();
});

describe("1283 fix 3: a switch to the open chat's tab re-reads a stale view", () => {
  it("re-reads now when its turn's record has not landed, and adopts it whole", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    reads.push(refused);
    await settleTurnView(null, CHAT, null);
    expect(recordPending(CHAT)).toBe(true);
    app.view = "note";
    reads.push(async () => WHOLE);
    await showContentOf({ kind: "chat", session: CHAT });
    await vi.advanceTimersByTimeAsync(0);
    expect(app.events).toBe(WHOLE);
    expect(recordPending(CHAT)).toBe(false);
  });

  it("never adopts a short read, nor reads while a turn runs, nor when nothing is pending", async () => {
    vi.useFakeTimers();
    onScreen(WHOLE);
    // Nothing pending: no read at all (the scripted read stays unread).
    reads.push(async () => BEFORE);
    await showContentOf({ kind: "chat", session: CHAT });
    await vi.advanceTimersByTimeAsync(0);
    expect(reads.length).toBe(1);
    expect(app.events).toBe(WHOLE);
    reads.length = 0;
    // Pending, but the read is shorter than the screen: the view stays.
    reads.push(refused);
    await settleTurnView(null, CHAT, null);
    reads.push(async () => BEFORE);
    await showContentOf({ kind: "chat", session: CHAT });
    await vi.advanceTimersByTimeAsync(0);
    expect(app.events).toBe(WHOLE);
    // A turn running: no read.
    reads.length = 0;
    app.busy = true;
    reads.push(async () => BEFORE);
    await showContentOf({ kind: "chat", session: CHAT });
    expect(reads.length).toBe(1);
  });
});
