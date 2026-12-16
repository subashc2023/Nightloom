// The full review of 2026-12-16, should-fix 2 (and nit 5): an aside the usage limit stopped keeps its limit card on the
// phone across a reload — the Mac's rows carry the pause and when the Mac continues it; the phone takes the newest such
// exchange back as the sheet's card. And the phone's Continue bubble says what the Mac sends, agent ids included.
import { describe, expect, it } from "vitest";
import { asideContinueWords, limitedFromList, pastAsides, type AsideRow } from "./client";
import { resumeMessage } from "../lib/limit";

const limit = { chat: "c1", resets_at: 1_800_000_000, window: "five_hour", text: "limit", resume_at: 1_800_000_030, paused_at: 1_799_990_000, subagents: ["toolu_a"], agents: [{ tool_use_id: "toolu_a", agent_id: "ag1", description: "half one", status: "running" }] };
const row = (seq: number, over: Partial<AsideRow> = {}): AsideRow => ({ thread: 2, open: true, seq, question: `q${seq}`, answer: `a${seq}`, error: null, cancelled: false, asking: false, at: null, ...over });

describe("full review should-fix 2: the aside limit card survives a reload", () => {
  it("the newest exchange, stopped by the limit, comes back as the card with its pause and the Mac's set time", () => {
    const list = [row(4), row(5, { error: "You've hit your limit", limit, model: "claude-opus-5-5" })];
    const a = limitedFromList("c1", list)!;
    expect(a).toMatchObject({ chat: "c1", seq: 5, thread: 2, state: "failed", mac: true, figures: { model: "claude-opus-5-5" } });
    expect(a.limit).toMatchObject({ resets_at: 1_800_000_000, resume_at: 1_800_000_030, paused_at: 1_799_990_000 });
    expect(a.limit?.agents?.[0]?.agent_id).toBe("ag1");
    // It is the sheet's card, so Earlier asides leaves it out.
    expect(pastAsides(list, a.seq).map((p) => p.seq)).toEqual([4]);
  });

  it("nothing when the newest has no limit, asks now, or was stopped by his hand; a host before the field: nothing", () => {
    expect(limitedFromList("c1", [row(5, { limit }), row(6)])).toBeNull();
    expect(limitedFromList("c1", [row(5, { limit }), row(6, { asking: true, answer: "" })])).toBeNull();
    expect(limitedFromList("c1", [row(5, { limit, cancelled: true })])).toBeNull();
    expect(limitedFromList("c1", [row(5)])).toBeNull();
  });

  it("nit 5: the Continue bubble is the Mac's message, the stopped agent's id included", () => {
    const words = asideContinueWords(limit);
    expect(words).toContain("ag1");
    expect(words).toBe(resumeMessage({ subagents: ["toolu_a"], agents: limit.agents }));
  });
});
