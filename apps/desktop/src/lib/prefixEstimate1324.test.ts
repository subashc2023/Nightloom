// Item 1324 (his 2026-12-16: "how did this shit compact from 299k to 293k bro..."): PoC 7's log had a compaction
// that a redo of the message before it rewound away; the replies after that ran on the full chat (~293k) and were
// read as the first replies of a fresh start, so the "fixed prefix" came out ~285k and the dial read ~293k right
// after the next compaction. A rewound compaction is no fresh start.
import { beforeEach, describe, expect, it } from "vitest";
import { fixedPrefixOf, knownPrefix, resetPrefixes, seededContext } from "./prefixEstimate";
import type { SessionEvent } from "./types";

const at = "2026-12-02T16:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at }) as SessionEvent;
const reply = (input: number): SessionEvent =>
  ({ event: "assistant_message", model: "m", blocks: [{ type: "text", text: "ok" }], stop_reason: null, usage: { input_tokens: input, output_tokens: 1_000 }, at }) as unknown as SessionEvent;
const comp = (brief: string): SessionEvent =>
  ({ event: "hand_off", brief, context: 300_000, reason: "compact", compact: { from_session: "a", record: "/r", turn: "T", trigger: "auto-cold" }, at }) as unknown as SessionEvent;
const rewind = (to: number): SessionEvent => ({ event: "rewind", to, at }) as unknown as SessionEvent;

beforeEach(() => resetPrefixes());

// 0 user, 1 reply (40k: the true prefix), 2 user, 3 reply (300k), 4 compaction, 5 rewind to 2 (redo of 2),
// 6 the same message again, 7 reply on the full chat (292k), 8 the next compaction.
const log = [user("hi"), reply(40_000), user("x".repeat(4_000)), reply(300_000), comp("s".repeat(32_000)), rewind(2), user("x".repeat(4_000)), reply(292_000), comp("t".repeat(36_000))];

describe("1324: a rewound compaction is no fresh start", () => {
  it("the fixed prefix is the log start's first reply, not a full-chat reply after a dead compaction", () => {
    const p = fixedPrefixOf(log);
    expect(p).not.toBeNull();
    expect(p!).toBeLessThan(45_000);
  });
  it("the dial right after the live compaction reads prefix + summary (~50k), not ~293k", () => {
    const s = seededContext(log, knownPrefix("poc7", log));
    const used = s && "used" in s ? s.used : null;
    expect(used).not.toBeNull();
    expect(used!).toBeLessThan(60_000);
  });
});
