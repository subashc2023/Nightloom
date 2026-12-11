// Item 1253 (his report 2026-12-11): the first send after a compaction writes the new seed by his choice —
// no "Cache missed" toast; an Undo that resumed the old session is judged as before.
import { describe, expect, it } from "vitest";
import { turnMissToast, turnRead } from "./cacheCost";
import type { SessionEvent } from "./types";

const at = "2026-12-11T19:24:30Z";
const sess = (id: string): SessionEvent => ({ event: "agent_session", agent: "claude-code", id, at }) as SessionEvent;
const reply = (input: number, read: number): SessionEvent =>
  ({ event: "assistant_message", text: "ok", usage: { input_tokens: input, output_tokens: 500, cache_read_tokens: read, cache_write_tokens: input - read }, at }) as unknown as SessionEvent;
const user = { event: "user_message", text: "q", at } as unknown as SessionEvent;
const comp = { event: "hand_off", brief: "seed", context: 220_677, reason: "compact", compact: { from_session: "a", record: "/r", turn: "T1", trigger: "auto-cold" }, at } as SessionEvent;

describe("1253: no miss toast for the first send after a compaction", () => {
  it("a compaction between the replies is chosen: no toast", () => {
    const evs = [sess("a"), reply(220_000, 219_000), comp, sess("b"), user, reply(60_754, 0)];
    expect(turnRead(evs, 1)?.chosen).toBe(true);
    expect(turnMissToast(evs, 1, 3.41, null)).toBeNull();
  });

  it("an undone compaction (old session resumed) is judged as before", () => {
    const evs = [sess("a"), reply(220_000, 219_000), comp, sess("b"), sess("a"), user, reply(221_000, 0)];
    expect(turnRead(evs, 1)?.chosen).toBe(false);
    expect(turnMissToast(evs, 1, 3.41, null)).toMatch(/^Cache missed on this turn/);
  });
});
