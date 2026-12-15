import { afterEach, describe, expect, it, vi } from "vitest";
import { ENDED_FOR_MS, rereadUntilHeld } from "./endedRead";
import { holdsEnded } from "../lib/turnEndView";

/**
 * Item 1283 fix 4 (the phone): the turn's-end read is asked again until it holds the turn, and a read holds it only
 * when it moves past the screen the turn started on — never because it is merely whole.
 */
const ev = (event: string) => ({ event });
const BASE = [ev("session_created"), ev("user_message"), ev("assistant_message")];

afterEach(() => vi.useRealTimers());

describe("1283 fix 4: a read holds the ended turn only when it moves past the screen", () => {
  it("his own messages and metadata do not count; a reply or a tool result does", () => {
    // The phone's screen carries his unrecorded sent messages past the log's end.
    const shown = [...BASE, ev("user_message"), ev("user_message")];
    expect(holdsEnded(shown, [...BASE, ev("user_message")])).toBe(false);
    expect(holdsEnded(shown, [...BASE, ev("user_message"), ev("title"), ev("agent_session")])).toBe(false);
    expect(holdsEnded(shown, [...BASE, ev("user_message"), ev("assistant_message")])).toBe(true);
    expect(holdsEnded(shown, [...BASE, ev("tool_result")])).toBe(true);
  });
});

describe("1283 fix 4: the phone's turn's-end read is asked again until it lands", () => {
  it("short and refused reads are asked again at the Mac's waits; the loop ends when one lands", async () => {
    vi.useFakeTimers();
    const results = [false, false, false, true, true];
    const tries: number[] = [];
    let t = 0;
    const done = rereadUntilHeld(
      async () => {
        tries.push(t);
        const r = results.shift()!;
        if (tries.length === 2) throw new Error("the chat is running a turn");
        return r;
      },
      () => true,
    );
    for (const step of [500, 1_000, 2_000, 4_000]) {
      t += step;
      await vi.advanceTimersByTimeAsync(step);
    }
    expect(await done).toBe(true);
    expect(tries).toEqual([500, 1_500, 3_500, 7_500]);
  });

  it("stops when another chat is on screen or a newer turn's end takes over", async () => {
    vi.useFakeTimers();
    let wanted = true;
    let n = 0;
    const done = rereadUntilHeld(async () => (n++, false), () => wanted);
    await vi.advanceTimersByTimeAsync(1_500);
    expect(n).toBe(2);
    wanted = false;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(await done).toBe(false);
    expect(n).toBe(2);
  });

  it("gives up after its time (the chat's next open reads the log whole)", async () => {
    vi.useFakeTimers();
    let n = 0;
    const done = rereadUntilHeld(async () => (n++, false), () => true);
    await vi.advanceTimersByTimeAsync(ENDED_FOR_MS + 60_000);
    expect(await done).toBe(false);
    // 6 quick tries (30.5 s) then every 30 s to 15 min.
    expect(n).toBe(6 + Math.floor((ENDED_FOR_MS - 30_500) / 30_000) + 1);
  });
});
