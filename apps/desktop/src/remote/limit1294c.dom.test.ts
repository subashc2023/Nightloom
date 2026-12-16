// @vitest-environment happy-dom
// Item 1294c: the L2 limit card's gaps after 1294b — (1) in a narrow column (the Mac aside, the phone) it stacks and
// never ellipsizes its reason or times; (2) the phone's aside sheet draws the same card from the Mac's aside pause,
// and every phone ring fills from the Mac's real pause time (`paused_at`), not from when the page first saw it.
import { describe, expect, it } from "vitest";
import { asideLimitOf, phoneLimitPause, type LimitPauseWire } from "./client";
import { phoneAsideEnd, phoneAsideLimit } from "../lib/asidePhone";
import { resumeMessage, type LimitPause } from "../lib/limit";
import card from "../lib/LimitCard.svelte?raw";
import { phoneAsideLimitModel, phoneChatLimitModel } from "./limitModel";

const agents = [{ tool_use_id: "toolu_a", agent_id: "ag1", description: "half one", status: "running" }];
const macPause: LimitPause = {
  session: "c1",
  resetsAtMs: 1_800_000_000_000,
  window: "five_hour",
  text: "You've hit your 5-hour limit",
  subagents: ["toolu_a"],
  agents,
  hitAtMs: 1_799_990_000_400,
};

describe("1294c (1): the card fits a narrow column", () => {
  const style = card.slice(card.indexOf("<style>"));
  const rule = (sel: string) => {
    const i = style.indexOf(`${sel} {`);
    return i < 0 ? "" : style.slice(i, style.indexOf("}", i));
  };
  it("the reason and the times never ellipsize", () => {
    expect(rule("  .lm2-head")).not.toBe("");
    expect(rule("  .lm2-head")).not.toContain("ellipsis");
    expect(rule("  .lm2-head")).not.toContain("nowrap");
    expect(rule("  .lm2-sub")).not.toBe("");
    expect(rule("  .lm2-sub")).not.toContain("ellipsis");
    expect(rule("  .lm2-sub")).not.toContain("nowrap");
  });
  it("under 480 px the button stacks under the words and the times go one per line", () => {
    const i = style.indexOf("@container (max-width: 480px)");
    expect(i).toBeGreaterThan(0);
    const q = style.slice(i, i + 700);
    expect(q).toMatch(/\.lm2-body \{\s*flex-wrap: wrap/);
    expect(q).toMatch(/\.lm2-acts \{\s*flex: 1 0 100%/);
    expect(q).toMatch(/\.lm2-sub \{\s*flex-direction: column/);
  });
  it("each time stays whole", () => {
    expect(card).toContain('<span class="lm2-seg">{reset ? `reset at ${at}` : `resets at ${at}`}</span>');
    expect(rule("  .lm2-seg")).toContain("white-space: nowrap");
  });
});

describe("1294c (2): the pause reaches the phone whole", () => {
  it("the Mac's aside end carries when it paused, the subagents and their agent ids", () => {
    const l = phoneAsideLimit(macPause, 1_800_000_030_000);
    expect(l).toEqual({ chat: "c1", resets_at: 1_800_000_000, window: "five_hour", text: macPause.text, resume_at: 1_800_000_030, paused_at: 1_799_990_000, subagents: ["toolu_a"], agents });
    const end = phoneAsideEnd("c1", 3, 7, { seq: 7, question: "q", partial: "", answer: "", error: "limit", cancelled: false, limit: macPause });
    expect(end.limit?.paused_at).toBe(1_799_990_000);
  });

  it("the phone reads them off the aside end, dropping a malformed agent", () => {
    const l = asideLimitOf({ chat: "c1", resets_at: 1_800_000_000, window: "five_hour", text: "x", paused_at: 1_799_990_000, subagents: ["toolu_a", 4], agents: [...agents, { nope: 1 }] })!;
    expect(l.paused_at).toBe(1_799_990_000);
    expect(l.subagents).toEqual(["toolu_a"]);
    expect(l.agents).toEqual(agents);
  });

  it("the ring fills from the Mac's pause; only a host before paused_at falls back to when the page saw it", () => {
    const w: LimitPauseWire = { chat: "c1", resets_at: 1_800_000_000, window: "five_hour", text: "x", subagents: ["toolu_a"], agents, paused_at: 1_799_990_000 };
    const p = phoneLimitPause(w, 1_799_999_000_000);
    expect(p.hitAtMs).toBe(1_799_990_000_000);
    expect(p.resetsAtMs).toBe(1_800_000_000_000);
    // The fold shows the exact message the Mac sends: with the agent ids, as the Mac's own pause names them.
    expect(resumeMessage(p)).toBe(resumeMessage(macPause));
    const old = phoneLimitPause({ chat: "c1", resets_at: 1_800_000_000 }, 1_799_999_000_000);
    expect(old.hitAtMs).toBe(1_799_999_000_000);
    expect(old.agents).toEqual([]);
  });

  it("the phone chat card and the aside sheet's card both use it; the aside's is the Mac's L2 card (Jarvis)", () => {
    // Full review should-fix 3 (item 980): the card models, called — not Remote.svelte's text.
    const w: LimitPauseWire = { chat: "c1", resets_at: 1_800_000_000, window: "five_hour", text: "x", subagents: ["toolu_a"], agents, paused_at: 1_799_990_000 };
    const seen = new Map<string, number>();
    let went = 0;
    const chat = phoneChatLimitModel(w, { nowMs: 1_799_999_000_000, seen, can: true, go: () => went++ });
    expect(chat.pause.hitAtMs).toBe(1_799_990_000_000);
    expect(resumeMessage(chat.pause)).toBe(resumeMessage(macPause));
    const a = { chat: "c1", seq: 7, thread: 3, question: "q", answer: "", state: "failed" as const, limit: w };
    const aside = phoneAsideLimitModel(a, { nowMs: 1_799_999_000_000, seen, busy: false, online: true, go: () => went++ })!;
    expect(aside.pause.hitAtMs).toBe(1_799_990_000_000);
    expect(aside.can).toBe(true);
    aside.go();
    chat.go();
    expect(went).toBe(2);
    // Not while it asks, nor with no limit; a thread unknown here cannot Continue (the Mac can).
    expect(phoneAsideLimitModel({ ...a, state: "asking" }, { nowMs: 0, seen, busy: false, online: true, go: () => {} })).toBeNull();
    expect(phoneAsideLimitModel({ ...a, limit: undefined }, { nowMs: 0, seen, busy: false, online: true, go: () => {} })).toBeNull();
    expect(phoneAsideLimitModel({ ...a, thread: null }, { nowMs: 0, seen, busy: false, online: true, go: () => {} })!.can).toBe(false);
    // A host before paused_at: the ring starts when this page first saw it, and stays there.
    const old = { chat: "c-old", resets_at: 1_800_000_000 };
    const fresh = new Map<string, number>();
    expect(phoneChatLimitModel(old, { nowMs: 5_000, seen: fresh, can: true, go: () => {} }).pause.hitAtMs).toBe(5_000);
    expect(phoneChatLimitModel(old, { nowMs: 9_000, seen: fresh, can: true, go: () => {} }).pause.hitAtMs).toBe(5_000);
  });
});
