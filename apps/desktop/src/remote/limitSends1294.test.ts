// Item 1294 (w-fr-mac's `LimitCard.sends`, follow-up): the phone's limit cards say what their Continue sends, as the
// Mac's card does — the chat's from the host's own resume entry (on the wire as `sends`: a continue-later's message the
// phone cannot work out), the aside sheet's from the words the Mac's aside Continue sends (`asideContinueWords`).
import { describe, expect, it } from "vitest";
import { asideContinueWords, type LimitPauseWire } from "./client";
import { phoneAsideLimitModel, phoneChatLimitModel } from "./limitModel";

const agents = [{ tool_use_id: "toolu_a", agent_id: "ag1", description: "half one", status: "running" }];
const w: LimitPauseWire = { chat: "c1", resets_at: 1_800_000_000, window: "five_hour", text: "x", subagents: ["toolu_a"], agents, paused_at: 1_799_990_000 };

describe("1294: what the phone's Continue sends", () => {
  it("the chat card shows the host's continue message when the host names it — a continue-later's own", () => {
    const asked: LimitPauseWire = { chat: "c1", resets_at: 1_800_000_000, window: "asked", text: "asked to be continued", sends: "Pick up the refactor where you stopped." };
    const card = phoneChatLimitModel(asked, { nowMs: 1_799_999_000_000, seen: new Map(), can: true, go: () => {} });
    expect(card.sends).toBe("Pick up the refactor where you stopped.");
  });

  it("a host that names none leaves it unset (the card falls back to the pause's own resume message)", () => {
    const card = phoneChatLimitModel(w, { nowMs: 1_799_999_000_000, seen: new Map(), can: true, go: () => {} });
    expect(card.sends).toBeUndefined();
  });

  it("the aside sheet's card shows the words the Mac's aside Continue sends", () => {
    const a = { chat: "c1", seq: 7, thread: 3, question: "q", answer: "", state: "failed" as const, limit: w };
    const card = phoneAsideLimitModel(a, { nowMs: 1_799_999_000_000, seen: new Map(), busy: false, online: true, go: () => {} })!;
    expect(card.sends).toBe(asideContinueWords(w));
    expect(card.sends).toContain("ag1");
  });
});
