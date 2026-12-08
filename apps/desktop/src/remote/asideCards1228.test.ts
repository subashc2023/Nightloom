// Item 1228: a phone (Away) aside shows every card kind in full — the phone chat's own card (question, plan, secret,
// drive, stuck, Playwright, a plain call), not a "waits on the Mac" line — and offers only what an aside's answer
// carries (the Mac's aside card: no note, no Always, no Later, no Rules, no plan Ask/Auto).
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { phoneAsideAsk } from "../lib/asideAsk.svelte";
import { cardKind, parseAsideAsk, phoneCardExtras } from "./client";

const told = (seq: number, call: { id: string; name: string; input?: unknown } | null, reason?: string) =>
  parseAsideAsk(JSON.stringify(phoneAsideAsk({ seq, call, reason })));

describe("item 1228: the phone reads every kind of aside card", () => {
  it("each kind arrives as the aside's card, the kind the chat's card draws", () => {
    const kinds: [string, unknown, string][] = [
      ["AskUserQuestion", { questions: [{ question: "Which?", options: [{ label: "A" }, { label: "B" }] }] }, "question"],
      ["ExitPlanMode", { plan: "1. do it" }, "plan"],
      ["Bash", { command: "ls" }, "call"],
      ["mcp__playwright__browser_navigate", { url: "https://example.com" }, "playwright"],
    ];
    for (const [name, input, kind] of kinds) {
      const got = told(3, { id: `c-${name}`, name, input })!;
      expect(got.seq).toBe(3);
      expect(got.card).toMatchObject({ id: `c-${name}`, name, input, aside: 3 });
      expect(cardKind(got.card!)).toBe(kind);
    }
  });

  it("the model's reason rides along (the Playwright card shows it); a gone card carries none", () => {
    const got = told(4, { id: "p", name: "mcp__playwright__browser_click", input: {} }, "Opening the page to check it.")!;
    expect(got.card!.reason).toBe("Opening the page to check it.");
    expect(told(4, null, "stale")).toEqual({ seq: 4, card: null });
  });
});

describe("item 1228: an aside's card offers only what the aside's answer carries", () => {
  it("in an aside: no note, Always, Later, Rules or plan Ask/Auto; in the chat: all of them", () => {
    expect(phoneCardExtras({ aside: 3 })).toEqual({ note: false, always: false, later: false, rules: false, planThen: false });
    expect(phoneCardExtras({})).toEqual({ note: true, always: true, later: true, rules: true, planThen: true });
  });

  it("the phone's aside draws the chat's own card, not a waits-on-the-Mac line", () => {
    const src = readFileSync(new URL("./Remote.svelte", import.meta.url), "utf8");
    const aside = src.slice(src.indexOf("{#snippet asideCard()}"), src.indexOf("{/snippet}", src.indexOf("{#snippet asideCard()}")));
    expect(aside).toContain("{@render cardBody(sreq)}");
    expect(src).not.toContain("waits for your answer on the Mac");
    // The chat's cards and the aside's are one snippet.
    expect(src.match(/\{@render cardBody\(/g)).toHaveLength(2);
    const body = src.slice(src.indexOf("{#snippet cardBody("), src.indexOf("{/snippet}", src.indexOf("{#snippet cardBody(")));
    for (const k of ['kind === "question"', 'kind === "plan"', 'kind === "secret"', 'kind === "drive"', 'kind === "stuck"', 'kind === "playwright"'])
      expect(body).toContain(k);
    expect(body).toContain("phoneCardExtras(req)");
  });
});
