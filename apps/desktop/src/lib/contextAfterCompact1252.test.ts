// Item 1252 (his report 2026-12-11, "can it not show the context right after ocmpact"): right after a
// compaction the context reads the seed's size, marked as an estimate, on the Mac and the phone; the first
// reply's real figure replaces it; an undone compaction gives the full chat's figure back.
import { describe, expect, it } from "vitest";
import { seedTokens, SEED_CHARS_PER_TOKEN } from "./autoCompact";
import { contextLine } from "../remote/look";
import type { SessionEvent } from "./types";

const at = "2026-12-11T11:00:00Z";
const seed = "x".repeat(30_000);
const sess = (id: string): SessionEvent => ({ event: "agent_session", agent: "claude-code", id, at }) as SessionEvent;
const comp = (from: string): SessionEvent =>
  ({ event: "hand_off", brief: seed, context: 300_000, reason: "compact", compact: { from_session: from, record: "/r", turn: "T1", trigger: "auto-cold" }, at }) as SessionEvent;
const reply = (input: number): SessionEvent =>
  ({ event: "assistant_message", text: "ok", usage: { input_tokens: input, output_tokens: 1_000 }, at }) as unknown as SessionEvent;
const all = (evs: SessionEvent[]) => evs.map(() => true);

describe("1252: context right after a compaction", () => {
  it("reads the seed's size at the service's 3 characters per token", () => {
    expect(SEED_CHARS_PER_TOKEN).toBe(3);
    expect(seedTokens([sess("a"), reply(299_000), comp("a"), sess("b")])).toBe(10_000);
  });

  it("no live compaction, no seed figure (an undone one gives the full chat back)", () => {
    expect(seedTokens([sess("a"), reply(5_000)])).toBeNull();
    expect(seedTokens([sess("a"), reply(299_000), comp("a"), sess("b"), sess("a")])).toBeNull();
  });

  // ~~the seed alone (10_000)~~ — item 1300: the seed (÷ 4) plus the measured fixed prefix, or pending with none.
  it("the phone: an estimate, marked so, until the first reply; then the real figure", () => {
    const fresh = [sess("a"), reply(299_000), comp("a"), sess("b")];
    // This log's only reply carried no blocks, so its whole context reads as the prefix (300_000); the seed ÷ 4 on top.
    expect(contextLine(fresh, all(fresh))).toMatchObject({ used: 300_000 + 7_500, warmUntil: null, estimated: true });
    const after = [...fresh, reply(40_000)];
    expect(contextLine(after, all(after)).used).toBe(41_000);
    expect(contextLine(after, all(after)).estimated).toBeFalsy();
  });
});
