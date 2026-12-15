import { describe, expect, it } from "vitest";
import { asideCarryTokens, carryNote, phoneCarryTokens } from "./asideCarry";
import { asideCarryText } from "./asideQuote";
import { estimateTokens } from "./tokens";
import { asideOwnCache } from "./cache";

const MIN = 60_000;
const T0 = 1_800_000_000_000;
const answered = (q: string, a: string) => ({ question: q, partial: a });

describe("item 1266: what an aside's next question re-sends of its own", () => {
  it("is 0 for a plain first question, and the framed thread once it has answers", () => {
    expect(asideCarryTokens(null)).toBe(0);
    expect(asideCarryTokens({ quote: null, turns: [] })).toBe(0);
    expect(asideCarryTokens({ quote: null, turns: [{ question: "q", partial: "" }] })).toBe(0);
    const a = { quote: null, turns: [answered("why?", "because ".repeat(400)), answered("and then?", "then ".repeat(200))] };
    const prior = a.turns.map((t) => ({ question: t.question, answer: t.partial }));
    expect(asideCarryTokens(a)).toBe(estimateTokens(asideCarryText(a, prior, "")));
    expect(asideCarryTokens(a)).toBeGreaterThan(500);
  });
  it("grows with every exchange, as the measured writes did", () => {
    const turns = [answered("one", "x ".repeat(300))];
    const one = asideCarryTokens({ quote: null, turns });
    turns.push(answered("two", "y ".repeat(300)));
    expect(asideCarryTokens({ quote: null, turns })).toBeGreaterThan(one);
  });
  it("on the phone: the open composer thread the server continues, none for a passage's or one still asking", () => {
    const t = (open: boolean, quote: string | null, answers: string[], asking = false) => ({
      open,
      quote,
      turns: answers.map((a, i) => ({ question: `q${i}`, answer: a, asking: asking && i === answers.length - 1 })),
    });
    expect(phoneCarryTokens(null)).toBe(0);
    expect(phoneCarryTokens([t(false, null, ["closed ".repeat(100)])])).toBe(0);
    expect(phoneCarryTokens([t(true, "a passage", ["p ".repeat(100)])])).toBe(0);
    expect(phoneCarryTokens([t(true, null, ["a ".repeat(100), ""], true)])).toBe(0);
    expect(phoneCarryTokens([t(true, null, ["a ".repeat(100)])])).toBeGreaterThan(0);
    // A flat list (older host): open rows grouped by thread.
    const rows = [
      { thread: 1, open: true, question: "q1", answer: "a ".repeat(100) },
      { thread: 1, open: true, question: "q2", answer: "b ".repeat(100) },
    ];
    expect(phoneCarryTokens(rows)).toBeGreaterThan(phoneCarryTokens([rows[0]!]));
  });
  it("says so in one short line", () => {
    expect(carryNote(0)).toBe("");
    expect(carryNote(25_918)).toBe("Includes this aside's own ~26k, re-sent each question");
    expect(carryNote(1_500)).toBe("Includes this aside's own ~1.5k, re-sent each question");
  });
});

describe("item 1266: an aside on another model goes cold when the chat moves on", () => {
  it("keeps its hour while the chat has no newer reply", () => {
    const c = asideOwnCache([{ readAt: T0 - 10 * MIN }], T0, T0 - 20 * MIN);
    expect(c.warm).toBe(true);
    expect(c.chatMoved).toBeUndefined();
    expect(asideOwnCache([{ readAt: T0 - 10 * MIN }], T0, null).warm).toBe(true);
  });
  it("is cold, from the chat's reply, once the chat replied after its newest answer", () => {
    const c = asideOwnCache([{ readAt: T0 - 30 * MIN }, { readAt: T0 - 10 * MIN }], T0, T0 - 5 * MIN);
    expect(c.warm).toBe(false);
    expect(c.chatMoved).toBe(true);
    expect(c.warmUntil).toBe(T0 - 5 * MIN);
    expect(c.remainingMs).toBeLessThanOrEqual(0);
  });
  it("stays cold as before with no answer or past its hour", () => {
    expect(asideOwnCache([], T0, T0).warm).toBe(false);
    expect(asideOwnCache([{ readAt: T0 - 70 * MIN }], T0, T0 - 5 * MIN).chatMoved).toBeUndefined();
  });
});

