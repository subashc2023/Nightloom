import { afterEach, describe, expect, it, vi } from "vitest";
import type { SessionEvent } from "./types";

/**
 * Item 1283 (Nightloom under load), fix 2: a compaction's reload checks the chat on screen after its read,
 * never throws on a refused read and asks again. Reads are scripted (refused, slow, whole) with artificial delays.
 */
const RUNNING = "the chat is running a turn — the transcript is what is on screen, and it refreshes when the turn ends";
const reads: Array<() => Promise<SessionEvent[]>> = [];
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  transcript: vi.fn(() => (reads.shift() ?? (() => Promise.reject(new Error(RUNNING))))()),
  compactClaude: vi.fn(async () => ({ turn: 3 })),
}));

const { app } = await import("./state.svelte");
const { reloadOpen, forgetUnlanded, RELOAD_FOR_MS } = await import("./state/sessions.svelte");
const { compactNow } = await import("./compactCc.svelte");

const ev = (event: string, i: number) => ({ event, at: `t${i}` }) as unknown as SessionEvent;
const BEFORE = ["session_created", "user_message", "assistant_message"].map(ev);
const AFTER = [...BEFORE, ev("compact", 3)];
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

describe("1283 fix 2: a compaction's reload goes through one adopt-style helper", () => {
  it("adopts the read while the chat is on screen", async () => {
    onScreen(BEFORE);
    reads.push(async () => AFTER);
    expect(await reloadOpen(CHAT)).toBe(true);
    expect(app.events).toBe(AFTER);
  });

  it("checks the chat after the await: another chat opened meanwhile keeps its own view", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    reads.push(() => new Promise((r) => setTimeout(() => r(AFTER), 5_000)));
    const done = reloadOpen(CHAT);
    app.activeSessionId = "other";
    const other = [ev("session_created", 0)];
    app.events = other;
    await vi.advanceTimersByTimeAsync(5_000);
    expect(await done).toBe(false);
    expect(app.events).toBe(other);
    // Nor later: the background tries stop once another chat is on screen.
    reads.push(async () => AFTER);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(app.events).toBe(other);
  });

  it("a refused read never throws and is asked again until it lands", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    reads.push(refused, refused, refused, async () => AFTER);
    expect(await reloadOpen(CHAT)).toBe(false);
    expect(app.events).toBe(BEFORE);
    await vi.advanceTimersByTimeAsync(500 + 1_000);
    expect(app.events).toBe(BEFORE);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(app.events).toBe(AFTER);
  });

  it("a compaction whose reload is refused is not reported as not done", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    reads.push(refused, async () => AFTER);
    const toasts: string[] = [];
    const r = await compactNow(CHAT, null, (t) => toasts.push(t), async () => void (await reloadOpen(CHAT)));
    expect(r).toEqual({ turn: 3 });
    expect(toasts.some((t) => t.startsWith("Compact did not happen"))).toBe(false);
    await vi.advanceTimersByTimeAsync(500);
    expect(app.events).toBe(AFTER);
  });
});

describe("1283 review C: a reload never hides his just-sent message", () => {
  it("not adopted while a send runs (before or during the read); the retries stop then", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    const mine = [...BEFORE, ev("user_message", 9)];
    // He sends while the read is out: the read comes back, the view keeps his message.
    reads.push(() => new Promise((r) => setTimeout(() => r(AFTER), 1_000)));
    const done = reloadOpen(CHAT);
    app.events = mine;
    app.busy = true;
    await vi.advanceTimersByTimeAsync(1_000);
    expect(await done).toBe(false);
    expect(app.events).toBe(mine);
    // Nor later: the background tries end while the send runs.
    reads.push(async () => AFTER);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(app.events).toBe(mine);
    expect(reads.length).toBe(1);
  });

  it("a compaction's own busy still adopts; the retries end after RELOAD_FOR_MS", async () => {
    vi.useFakeTimers();
    onScreen(BEFORE);
    app.busy = true;
    reads.push(async () => AFTER);
    expect(await reloadOpen(CHAT, { busy: true })).toBe(true);
    expect(app.events).toBe(AFTER);
    app.busy = false;
    onScreen(BEFORE);
    let asked = 0;
    for (let i = 0; i < 100; i++) reads.push(() => (asked++, refused()));
    await reloadOpen(CHAT);
    await vi.advanceTimersByTimeAsync(RELOAD_FOR_MS + 60_000);
    const atBound = asked;
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    expect(asked).toBe(atBound);
    expect(atBound).toBeLessThan(12);
  });
});
