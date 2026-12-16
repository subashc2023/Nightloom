// Item 1300 (his 2026-12-15: "fifteen K after a compaction … doesn't just like general intro prompt and stuff already
// get you like forty K? This has to be a fucking lie"): an estimated context is the measured fixed prefix plus the
// thread or summary, or no figure — never the thread's text alone.
import { beforeEach, describe, expect, it } from "vitest";
import { fixedPrefixOf, knownPrefix, rememberPrefix, resetPrefixes, seededContext } from "./prefixEstimate";
import { contextLine } from "../remote/look";
import type { SessionEvent } from "./types";

const at = "2026-12-15T17:00:00Z";
const user = (text: string): SessionEvent => ({ event: "user_message", text, at }) as SessionEvent;
const reply = (input: number, text = "ok"): SessionEvent =>
  ({ event: "assistant_message", model: "m", blocks: [{ type: "text", text }], stop_reason: null, usage: { input_tokens: input, output_tokens: 1_000 }, at }) as unknown as SessionEvent;
const brief = "s".repeat(60_000); // 15k tokens at ÷ 4 — the "~15k" he saw
const comp: SessionEvent = { event: "hand_off", brief, context: 300_000, reason: "compact", compact: { from_session: "a", record: "/r", turn: "T", trigger: "auto-cold" }, at } as unknown as SessionEvent;
const all = (evs: SessionEvent[]) => evs.map(() => true);

beforeEach(() => resetPrefixes());

describe("1300: the fixed prefix, measured", () => {
  it("is the first reply's context less the thread it answered", () => {
    // 4000 chars of question = 1000 tokens; the reply's 400 chars = 100.
    expect(fixedPrefixOf([user("q".repeat(4000)), reply(40_000, "r".repeat(400))])).toBe(41_000 - 1_100);
  });
  it("takes the newest fresh start's first reply (after a compaction, less its brief)", () => {
    const evs = [user("hi"), reply(30_000), user("more"), reply(200_000), comp, reply(55_000)];
    expect(fixedPrefixOf(evs)).toBe(56_000 - 15_000 - 1);
  });
  it("is null with no measured reply", () => {
    expect(fixedPrefixOf([user("hi")])).toBeNull();
  });
});

describe("1300: right after a compaction", () => {
  const fresh = [user("hi"), reply(40_000), user("x".repeat(4_000)), reply(290_000), comp];

  it("the Mac: prefix + the summary — not the summary alone (the old ~15k)", () => {
    const s = seededContext(fresh, knownPrefix("c1", fresh));
    expect(s && "used" in s ? s.used : null).toBe(40_998 + 15_000);
  });
  it("the phone: the same figure, marked estimated, with its prefix", () => {
    const c = contextLine(fresh, all(fresh), "c1");
    expect(c.used).toBe(40_998 + 15_000);
    expect(c.estimated).toBe(true);
    expect(c.prefix?.tokens).toBe(40_998);
  });
  it("a chat with no reading of its own borrows the newest kept one, and says so", () => {
    rememberPrefix("other", 37_000);
    const lone = [comp];
    expect(knownPrefix("c2", lone)).toEqual({ tokens: 37_000, from: expect.stringContaining("another chat") });
    expect(contextLine(lone, all(lone), "c2").used).toBe(37_000 + 15_000);
  });
  it("no prefix anywhere: no small number — pending, measured on the next reply", () => {
    const lone = [comp];
    expect(seededContext(lone, knownPrefix("c3", lone))).toEqual({ pending: true });
    const c = contextLine(lone, all(lone), "c3");
    expect(c.used).toBeNull();
    expect(c.pending).toBe(true);
  });
  it("the first reply after it is exact again", () => {
    const after = [...fresh, reply(52_000)];
    expect(seededContext(after, knownPrefix("c1", after))).toBeNull();
    expect(contextLine(after, all(after), "c1")).toMatchObject({ used: 53_000 });
  });
});
