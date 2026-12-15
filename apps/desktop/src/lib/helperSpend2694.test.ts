import { describe, expect, it } from "vitest";
import { helperCount, helperSum, helperTip, helpersAfter, joinLastReply, withHelpers, type HelperRun } from "./helperSpend";
import { asideEvents } from "./asideTranscript";
import type { AsideTurn } from "./state.svelte";
import type { SessionEvent } from "./types";

const paid: HelperRun = { engine: "openrouter", model: "z-ai/glm-5.3", usd: 0.03, input: 9000, cached: 2000, output: 500 };
const plan: HelperRun = { engine: "chatgpt", input: 40000, cached: 30000, output: 1200 };
const at = "2026-12-15T11:00:00.000Z";

describe("2694: helper spend on a reply's cost chip", () => {
  it("sums the paid dollars apart from the plan helpers' tokens", () => {
    expect(helperSum([])).toBe(null);
    expect(helperSum([paid, plan, plan])).toEqual({ usd: 0.03, paid: 1, plan: 2, planTokens: 82400, runs: 3 });
    expect(helperSum([plan])?.usd).toBe(null);
  });

  it("adds the helpers' dollars to the reply's cost, and never invents one", () => {
    expect(withHelpers(0.04, [paid])).toBeCloseTo(0.07);
    expect(withHelpers(undefined, [paid])).toBeCloseTo(0.03);
    expect(withHelpers(0.04, [plan])).toBe(0.04);
    expect(withHelpers(undefined, [plan])).toBe(undefined);
    expect(withHelpers(undefined, undefined)).toBe(undefined);
  });

  it("counts the helpers on the chip and names the parts in two short lines, numbers first", () => {
    expect(helperCount([paid, plan])).toBe(" · 2 helpers");
    expect(helperCount([plan])).toBe(" · 1 helper");
    expect(helperCount(undefined)).toBe("");
    expect(helperTip([paid, plan])).toBe("$0.03 of it: 1 OpenRouter helper\n41k tokens: 1 plan helper, no $");
    expect(helperTip([plan, plan])?.split("\n")).toHaveLength(1);
    expect(helperTip([])).toBe(null);
  });

  it("finds the runs recorded after a reply, up to the next message", () => {
    const ev = [
      { event: "user_message", text: "go", at },
      { event: "assistant_message", model: "m", blocks: [], stop_reason: null, usage: { input_tokens: 1, output_tokens: 1 }, at },
      { event: "title", title: "t", at },
      { event: "helper_spend", runs: [paid], at },
      { event: "user_message", text: "more", at },
      { event: "assistant_message", model: "m", blocks: [], stop_reason: null, usage: { input_tokens: 1, output_tokens: 1 }, at },
      { event: "helper_spend", runs: [plan], at },
    ] as unknown as SessionEvent[];
    expect(helpersAfter(ev, 1)).toEqual([paid]);
    expect(helpersAfter(ev, 5)).toEqual([plan]);
    expect(helpersAfter(ev, 0)).toEqual([]);
  });

  it("the Mac transcript joins a turn's runs to its last reply, never past his message", () => {
    const items: { kind: string; footer?: { helpers?: HelperRun[] } | null }[] = [
      { kind: "user" },
      { kind: "assistant", footer: {} },
      { kind: "assistant", footer: {} },
    ];
    expect(joinLastReply(items, [paid])).toBe(true);
    expect(joinLastReply(items, [plan])).toBe(true);
    expect(items[2].footer?.helpers).toEqual([paid, plan]);
    expect(items[1].footer?.helpers).toBe(undefined);
    expect(joinLastReply([...items, { kind: "user" }], [paid])).toBe(false);
  });

  it("an aside's answer carries its helpers after the reply, as a chat turn records them", () => {
    const t: AsideTurn = {
      seq: 3,
      question: "q",
      partial: "A.",
      answer: "A.",
      error: null,
      cancelled: false,
      cacheRead: 0,
      at,
      helpers: [paid],
    };
    const ev = asideEvents({ turns: [t] });
    expect(ev.events.map((e) => e.event)).toEqual(["user_message", "assistant_message", "helper_spend"]);
    expect(helpersAfter(ev.events, 1)).toEqual([paid]);
    const none = asideEvents({ turns: [{ ...t, helpers: undefined }] });
    expect(none.events.map((e) => e.event)).toEqual(["user_message", "assistant_message"]);
  });
});
