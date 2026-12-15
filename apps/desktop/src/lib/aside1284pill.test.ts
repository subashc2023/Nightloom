/*
 * Item 1284 (his "If I highlight some text, it doesn't give me an option to click reply, comment, or any of those
 * things"): an aside's selection pill — Reply, Comment, Ask aside — whether or not its chat is the open one; a
 * passage's new aside lands in the aside's OWN chat (finishing 1274's "needs the chat open").
 */
import { beforeEach, describe, expect, it } from "vitest";
import { app, asideStash, switchAside, type Aside } from "./state.svelte";
import { draftAsideIn } from "./state/asides.svelte";
import { asidePillOffer } from "./asidePill";
import logicSrc from "./transcript/logic.svelte.ts?raw";

const parent = (): Aside => ({ id: 1, uid: "uid-1284", quote: null, draft: false, anchor: null, turns: [{ seq: 1, question: "q", partial: "a", answer: "a", error: null, cancelled: false, cacheRead: 0 }] }) as Aside;

describe("1284: an aside's selection pill off the open chat", () => {
  beforeEach(() => {
    switchAside(null);
    app.activeSessionId = "open-chat";
    app.asides = [];
    asideStash.clear();
  });
  it("Reply and Ask aside are not gated on the chat being open", () => {
    // The decision takes no "is the chat open" input at all: only the aside's own draft flag, engine and owner.
    expect(asidePillOffer({ draft: false, onClaudeCode: true, owner: "other-chat" })).toEqual({ reply: true, canAskFrom: true });
    expect(asidePillOffer({ draft: false, onClaudeCode: false, owner: "other-chat" })).toEqual({ reply: true, canAskFrom: false });
    expect(asidePillOffer({ draft: false, onClaudeCode: true, owner: null })).toEqual({ reply: true, canAskFrom: false });
    expect(asidePillOffer({ draft: true, onClaudeCode: true, owner: "other-chat" })).toEqual({ reply: false, canAskFrom: false });
    // The aside's own chat's engine decides Ask aside (askFrom is set only there), never the open chat's.
    expect(logicSrc).toContain('const canAsk = $derived(isChat ? offReason(app.connection?.engine, "asides") === null : inAside && !!src.askFrom && !!src.draftKey);');
  });
  it("a passage's new aside goes into the parent's own (stashed) chat, not the open one", () => {
    const p = parent();
    asideStash.set("other-chat", [p]);
    const child = draftAsideIn("other-chat", { text: "a", role: "assistant", ordinal: 1 } as never, p);
    expect(child).not.toBeNull();
    expect(app.asides).toHaveLength(0);
    expect(asideStash.get("other-chat")!.map((a) => a.id)).toEqual([1, child!.id]);
    expect(child!.draft).toBe(true);
    expect(child!.parent).toBeTruthy();
  });
  it("on the open chat it is the ordinary draft", () => {
    const p = parent();
    app.asides = [p];
    app.connection = { engine: "claude-code" } as typeof app.connection;
    const child = draftAsideIn("open-chat", { text: "a", role: "assistant", ordinal: 1 } as never, app.asides[0]!);
    expect(child).not.toBeNull();
    expect(app.asides.map((a) => a.id)).toContain(child!.id);
  });
});
